use super::*;
pub const BG: u32 = 0x222222;
pub const BAR: u32 = 0x292929;
pub const TEXT: u32 = 0xeeeeee;
pub const DIM: u32 = 0xa4a4a4;
pub const EDGE: u32 = 0x414141;
pub const ACCENT: u32 = 0x138ff8;
pub fn row() -> Div {
    div().flex().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn bytes(n: Option<u64>) -> String {
    let Some(mut b) = n.map(|x| x as f64) else {
        return "–".into();
    };
    for unit in ["bytes", "KB", "MB", "GB", "TB"] {
        if b < 1000. {
            return if b < 10. && b.fract() != 0. {
                format!("{b:.1} {unit}")
            } else {
                format!("{b:.0} {unit}")
            };
        }
        b /= 1000.;
    }
    format!("{b:.1} PB")
}
pub fn button(label: impl Into<SharedString>, cmd: &'static str, cx: &mut Cx) -> Stateful<Div> {
    let label = label.into();
    row()
        .id(SharedString::from(cmd))
        .role(Role::Button)
        .aria_label(cmd)
        .justify_center()
        .flex_shrink_0()
        .h(px(31.))
        .px_3()
        .rounded_full()
        .bg(rgb(0x444444))
        .hover(|s| s.bg(rgb(0x565656)))
        .active(|s| s.bg(rgb(ACCENT)))
        .cursor_pointer()
        .child(label)
        .on_click(cx.listener(move |app, _, w, cx| app.run(cmd, w, cx)))
}
fn place_list() -> Vec<(&'static str, &'static str, PathBuf)> {
    let h = home();
    vec![
        ("Favorites", "", PathBuf::new()),
        ("⌘", "Applications", "/Applications".into()),
        ("⌂", "Home", h.clone()),
        ("▤", "Desktop", h.join("Desktop")),
        ("◫", "Documents", h.join("Documents")),
        ("⇩", "Downloads", h.join("Downloads")),
        ("▧", "Pictures", h.join("Pictures")),
        ("Locations", "", PathBuf::new()),
        (
            "☁",
            "iCloud Drive",
            h.join("Library/Mobile Documents/com~apple~CloudDocs"),
        ),
        ("▱", "Macintosh HD", "/".into()),
        ("♲", "Trash", h.join(".Trash")),
    ]
}
impl Browser {
    fn side(&self, cx: &mut Cx) -> impl IntoElement {
        col()
            .id("places")
            .role(Role::List)
            .aria_label("Sidebar")
            .w(px(210.))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(BAR))
            .border_r_1()
            .border_color(rgb(EDGE))
            .px_2()
            .child(
                row()
                    .h(px(49.))
                    .pl(px(88.))
                    .child(button("◧", "Toggle Sidebar", cx).text_size(px(19.))),
            )
            .children(
                place_list()
                    .into_iter()
                    .enumerate()
                    .map(|(i, (icon, label, path))| {
                        if label.is_empty() {
                            return div()
                                .mt_3()
                                .mb_1()
                                .px_2()
                                .text_size(px(11.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(DIM))
                                .child(icon)
                                .into_any_element();
                        }
                        let title = if label == "Home" {
                            name(&path)
                        } else {
                            label.into()
                        };
                        row()
                            .id(("place", i))
                            .role(Role::ListItem)
                            .aria_label(title.clone())
                            .h(px(25.))
                            .px_2()
                            .rounded_md()
                            .gap_2()
                            .hover(|s| s.bg(rgba(0xffffff10)))
                            .when(path == self.pane().path(), |s| s.bg(rgb(EDGE)))
                            .child(
                                div()
                                    .w(px(17.))
                                    .text_center()
                                    .text_color(rgb(ACCENT))
                                    .text_size(px(17.))
                                    .child(icon),
                            )
                            .child(div().truncate().child(title))
                            .on_click(cx.listener(move |app, _, _, cx| app.go(path.clone(), cx)))
                            .into_any_element()
                    }),
            )
    }
    fn toolbar(&self, cx: &mut Cx) -> impl IntoElement {
        row()
            .h(px(52.))
            .px_2()
            .gap_1()
            .flex_shrink_0()
            .bg(rgb(BAR))
            .when(!self.sidebar, |s| {
                s.pl(px(95.)).child(button("◧", "Toggle Sidebar", cx))
            })
            .child(button("‹", "Back", cx).text_size(px(23.)))
            .child(button("›", "Forward", cx).text_size(px(23.)))
            .child(
                div()
                    .flex_1()
                    .mx_0()
                    .truncate()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name(self.pane().path())),
            )
            .child(button("↑", "Enclosing Folder", cx))
            .child(button("↻", "Reload", cx))
    }
    pub fn icon(&mut self, e: &Entry, size: f32, cx: &mut Cx) -> Div {
        let key = if e.is_folder() {
            "folder/".into()
        } else if e.is_package {
            e.name.clone()
        } else {
            e.path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        };
        if !self.icons.contains_key(&key) {
            self.icons.insert(key.clone(), None);
            let path = e.path.clone();
            let k = key.clone();
            let task = cx
                .background_executor()
                .spawn(async move { platform::icon(&path) });
            cx.spawn(async move |this, cx| {
                let image = task.await;
                this.update(cx, |app, cx| {
                    app.icons.insert(k, image);
                    cx.notify()
                })
                .ok();
            })
            .detach();
        }
        div()
            .size(px(size))
            .flex_shrink_0()
            .when_some(self.icons[&key].clone(), |d, icon| {
                d.child(img(icon).size_full().object_fit(ObjectFit::Contain))
            })
    }
    fn item(&mut self, i: usize, j: usize, cx: &mut Cx) -> Stateful<Div> {
        let p = &self.panes[i];
        let rows = p.rows.clone();
        let e = &rows[j];
        let selected = p.selected.contains(&e.path);
        let kind = if e.is_folder() {
            "Folder".into()
        } else {
            e.path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_uppercase()
        };
        let icon = self.icon(e, 19., cx);
        row()
            .id(("item", j))
            .w_full()
            .role(Role::ListItem)
            .aria_label(e.name.clone())
            .h(px(26.))
            .mx_0()
            .px_2()
            .gap_2()
            .rounded_md()
            .when(selected, |s| {
                s.bg(rgb(if self.active == i { 0x1267cd } else { EDGE }))
                    .text_color(rgb(0xffffff))
            })
            .when(e.is_hidden, |s| s.opacity(0.6))
            .child(
                div()
                    .text_color(rgb(DIM))
                    .w(px(6.))
                    .child(if e.is_folder() { "›" } else { "" }),
            )
            .child(icon)
            .child(div().flex_1().truncate().child(name(&e.path)))
            .child(
                row()
                    .gap_2()
                    .text_size(px(12.))
                    .when(!selected, |d| d.text_color(rgb(DIM)))
                    .child(div().w(px(160.)).child(platform::date(e.modified)))
                    .child(div().w(px(84.)).pr_2().text_right().child(bytes(e.size)))
                    .child(div().w(px(145.)).truncate().child(kind)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    app.active = i;
                    app.current().select(j, event.modifiers);
                    if event.click_count == 2 {
                        app.run("Open", w, cx)
                    }
                    cx.notify();
                }),
            )
    }
    fn body(&self, i: usize, cx: &mut Cx) -> impl IntoElement {
        let p = &self.panes[i];
        let n = p.rows.len();
        let status = if !self.message.is_empty() {
            self.message.clone()
        } else if p.selected.is_empty() {
            format!("{n} items")
        } else {
            format!("{} of {n} selected", p.selected.len())
        };
        col()
            .id(("pane", i))
            .flex_1()
            .min_w_0()
            .h_full()
            .child(
                row()
                    .h(px(28.))
                    .bg(rgb(BAR))
                    .border_b_1()
                    .border_color(rgb(EDGE))
                    .px_4()
                    .gap_2()
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(div().pl_3().flex_1().child("Name  ⌃"))
                    .child(div().w(px(160.)).child("Date Modified"))
                    .child(div().w(px(84.)).text_right().pr_2().child("Size"))
                    .child(div().w(px(145.)).child("Kind")),
            )
            .when_else(
                n > 0,
                |s| {
                    s.child(
                        uniform_list(
                            ("files", i),
                            n,
                            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                                range.map(|j| app.item(i, j, cx)).collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&p.scroll)
                        .flex_1()
                        .mt_1(),
                    )
                },
                |s| {
                    s.child(row().flex_1().justify_center().text_color(rgb(DIM)).child(
                        if p.loading {
                            "Loading…".into()
                        } else if p.error.is_empty() {
                            "This folder is empty".into()
                        } else {
                            p.error.clone()
                        },
                    ))
                },
            )
            .child(
                row()
                    .h(px(31.))
                    .px_4()
                    .gap_3()
                    .text_size(px(12.))
                    .text_color(rgb(DIM))
                    .border_t_1()
                    .border_color(rgb(EDGE))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(p.path().display().to_string()),
                    )
                    .child(div().max_w(relative(0.5)).truncate().child(status)),
            )
    }
}
impl Render for Browser {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        w.set_window_title(&name(self.pane().path()));
        row()
            .id("browser")
            .role(Role::Application)
            .aria_label("Found")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .text_size(px(13.))
            .on_key_down(cx.listener(Self::key))
            .when(self.sidebar, |s| s.child(self.side(cx)))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.toolbar(cx))
                    .child(row().flex_1().min_h_0().child(self.body(0, cx))),
            )
    }
}
