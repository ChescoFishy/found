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
                    .mx_2()
                    .truncate()
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name(self.pane().path())),
            )
            .children(
                ["◫", "☷", "▥"]
                    .into_iter()
                    .zip(settings::MODES)
                    .enumerate()
                    .map(|(i, (l, c))| {
                        button(l, c, cx)
                            .text_size(px(18.))
                            .when(i == self.pane().opts.mode, |s| s.bg(rgb(0x626262)))
                    }),
            )
            .child(button("＋", "New Folder", cx))
            .child(button("⋯", "Actions", cx))
    }
    pub fn icon(&mut self, e: &Entry, size: f32, cx: &mut Cx) -> Div {
        let thumb = size > 32.
            && !e.is_dir
            && e.size.is_some_and(|n| n < 32_000_000)
            && matches!(
                e.path
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase()
                    .as_str(),
                "jpg" | "jpeg" | "png" | "gif" | "webp"
            );
        let key = if thumb {
            format!("{}:{}", e.path.display(), e.changed)
        } else if e.is_folder() {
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
            if self.icons.len() > 384 {
                self.icons.clear()
            }
            self.icons.insert(key.clone(), None);
            let path = e.path.clone();
            let k = key.clone();
            let task = cx.background_executor().spawn(async move {
                if thumb && let Some(img) = thumbnail(&path) {
                    return Some(img);
                }
                platform::icon(&path)
            });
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
}
impl Render for Browser {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        if let Some(path) = self.rename_after.take()
            && path.parent() == Some(self.pane().path())
            && self.panel.is_empty()
        {
            self.rename(vec![(path, false)], w, cx)
        }
        let width = (f32::from(w.viewport_size().width) - if self.sidebar { 210. } else { 0. })
            / self.panes.len() as f32;
        for p in &mut self.panes {
            p.drag = if p.selected.len() > 1 {
                Some(drag::Drag(Arc::new(
                    p.rows
                        .iter()
                        .filter(|e| p.selected.contains(&e.path))
                        .map(|e| (e.path.clone(), e.is_dir))
                        .collect(),
                )))
            } else {
                None
            };
            p.columns = if p.opts.mode == 0 {
                grid(width, p.opts.size)
            } else {
                1
            }
        }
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
            .on_pinch(cx.listener(|app, e: &PinchEvent, _, cx| {
                app.option("Zoom Icons", e.delta * app.pane().opts.size, cx)
            }))
            .when(self.sidebar, |s| s.child(self.side(cx)))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.toolbar(cx))
                    .when(self.ops.busy, |d| d.child(self.progress_bar(cx)))
                    .child(
                        row()
                            .flex_1()
                            .min_h_0()
                            .children((0..self.panes.len()).map(|i| self.body(i, width, cx))),
                    ),
            )
            .when(!self.panel.is_empty(), |s| {
                s.child(
                    row()
                        .absolute()
                        .inset_0()
                        .justify_center()
                        .bg(rgba(0x00000052))
                        .occlude()
                        .child(self.dialog(cx)),
                )
            })
    }
}
fn grid(width: f32, size: f32) -> usize {
    (((width - 16.) / (size + 38.)) as usize).max(1)
}
#[::core::prelude::v1::test]
fn grid_never_empty() {
    assert_eq!(grid(10., 200.), 1);
    assert_eq!(grid(500., 72.), 4)
}
fn thumbnail(path: &Path) -> Option<Arc<Image>> {
    let reader = ::image::ImageReader::open(path).ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if u64::from(w) * u64::from(h) > 24_000_000 {
        return None;
    }
    let img = ::image::open(path).ok()?.thumbnail(320, 320);
    let mut output = std::io::Cursor::new(Vec::new());
    img.write_to(&mut output, ::image::ImageFormat::Png).ok()?;
    Some(Arc::new(Image::from_bytes(
        ImageFormat::Png,
        output.into_inner(),
    )))
}
