//! A selection within Contents belongs to the inspector, not to the file pane.
use super::*;

pub(super) struct Preview {
    pub(super) path: PathBuf,
    row: usize,
    pub(super) text: Option<Arc<Text>>,
    picture: Option<Picture>,
    scroll: UniformListScrollHandle,
    reading: Option<Task<()>>,
    pub(super) editor: Option<Entity<editor::TextEditor>>,
    pub(super) editor_sub: Option<Subscription>,
    pub(super) saving: bool,
    pub(super) closing: bool,
    large: bool,
}

impl Details {
    pub(super) fn check_preview(&mut self, cx: &mut Cx) {
        if let Some(p) = &mut self.preview {
            if let Some(j) = self.inside.iter().position(|e| e.path == p.path) {
                p.row = j;
            } else {
                self.discard_preview(cx);
            }
        }
    }

    pub(super) fn discard_preview(&mut self, cx: &mut Cx) {
        if let Some(picture) = self.preview.take().and_then(|p| p.picture) {
            cx.defer(move |cx| cx.drop_image(picture.image, None));
        }
    }
}

#[cfg(feature = "snapshots")]
impl Details {
    pub(crate) fn preview_told(&self, cx: &App) -> Option<String> {
        if let Some(ed) = &self.editor {
            let e = ed.read(cx);
            return Some(format!(
                "editing {} dirty {}",
                name(&e.path),
                e.is_dirty()
            ));
        }
        let p = self.preview.as_ref()?;
        let edit_state = p
            .editor
            .as_ref()
            .map(|ed| format!(" editing dirty {}", ed.read(cx).is_dirty()))
            .unwrap_or_default();
        Some(format!(
            "contents preview {} text {} large {}{edit_state}",
            name(&p.path),
            p.text.is_some(),
            p.large
        ))
    }
}

impl Browser {
    pub(crate) fn contents_motion(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        let d = &mut self.details[i];
        let open = d.preview.as_ref().is_some_and(|p| !p.closing);
        let large = d.preview.as_ref().is_some_and(|p| p.large);
        let target = if !open {
            0.
        } else if large {
            1.
        } else {
            0.49
        };
        let height = theme::distance(("contents-drawer", i), target, w);
        if height != d.preview_height
            && open
            && !large
            && let Some(p) = &d.preview
        {
            d.scroll.scroll_to_item(p.row, ScrollStrategy::Nearest);
        }
        d.preview_height = height;
        if !open && d.preview_height == 0. {
            d.discard_preview(cx);
        }
    }

    fn preview_inside(&mut self, i: usize, j: usize, cx: &mut Cx) {
        let d = &mut self.details[i];
        let Some(entry) = d.inside.get(j) else { return };
        let path = entry.path.clone();
        let folder = entry.is_folder();
        let large = d.preview.as_ref().is_some_and(|p| p.large);
        d.discard_preview(cx);
        let from = path.clone();

        let reading = cx.spawn(async move |this, cx| {
            let (from_path, text, picture) = cx
                .background_executor()
                .spawn(async move {
                    if folder || text::is_away(&from) {
                        return (from, None, None);
                    }
                    if let Some(text) = text::read(&from, &[]) {
                        return (from, Some(Arc::new(text)), None);
                    }
                    let pic = platform::thumbnail(&from, 640.);
                    (from, None, pic)
                })
                .await;
            this.update(cx, |app, cx| {
                if let Some(p) = &mut app.details[i].preview
                    && p.path == from_path
                {
                    p.text = text;
                    p.picture = picture;
                    p.reading = None;
                    cx.notify();
                }
            })
            .ok();
        });
        d.preview = Some(Preview {
            path,
            row: j,
            text: None,
            picture: None,
            scroll: Default::default(),
            reading: Some(reading),
            editor: None,
            editor_sub: None,
            saving: false,
            closing: false,
            large,
        });
        cx.notify()
    }

    pub(super) fn inside_row(
        &self,
        i: usize,
        j: usize,
        e: &Entry,
        line: Div,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let path = e.path.clone();
        let leads = archive::leads_in(e);
        let open_path = path.clone();

        let selected = self.details[i]
            .preview
            .as_ref()
            .is_some_and(|p| !p.closing && p.path == path);
        let t = look();
        line.id(("contents-item", j))
            .role(Role::Button)
            .aria_label(name(&path))
            .aria_toggled(if selected {
                Toggled::True
            } else {
                Toggled::False
            })
            .rounded(theme::round(5.))
            .px(px(5.))
            .cursor_pointer()
            .when(selected, |d| d.bg(theme::part(t.accent, 0.16)))
            .when(!selected, |d| d.hover(|s| s.bg(look().hover)))
            .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if e.click_count() >= 2 {
                    if leads {
                        app.activate(i, cx);
                        if e.modifiers().platform {
                            app.new_tab(open_path.clone(), cx);
                        } else {
                            app.go(open_path.clone(), cx);
                        }
                    } else {
                        let file = open_path.clone();
                        cx.background_executor()
                            .spawn(async move {
                                settings::record_access(std::slice::from_ref(&file));
                                platform::open(vec![file]);
                            })
                            .detach();
                    }
                    return;
                }
                if !selected {
                    app.preview_inside(i, j, cx)
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    if !selected {
                        app.preview_inside(i, j, cx);
                    }
                    app.inspector_file_menu(i, path.clone(), None, w, cx)
                }),
            )
    }

    pub(super) fn inside_preview(
        &mut self,
        i: usize,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Option<Div> {
        let preview_height = self.details[i].preview_height;
        let (path, large, has_text, reading_done, editor, saving, text, pic, scroll) = {
            let p = self.details[i].preview.as_ref()?;
            (
                p.path.clone(),
                p.large,
                p.text.is_some(),
                p.reading.is_none(),
                p.editor.clone(),
                p.saving,
                p.text.clone(),
                p.picture.clone(),
                p.scroll.clone(),
            )
        };
        let t = look();
        let title = name(&path);
        let file_icon = self.picture_at(&path, 15., cx);
        let (icon, label) = if large {
            ("arrow.down.right.and.arrow.up.left", "Restore sections")
        } else {
            ("arrow.up.left.and.arrow.down.right", "Enlarge section")
        };
        let button = |id: &'static str, icon: &str, label: &str, close: bool, cx: &mut Cx| {
            row()
                .id(id)
                .role(Role::Button)
                .aria_label(tr(label))
                .size(px(21.))
                .justify_center()
                .rounded(theme::round(5.))
                .hover(|s| s.bg(look().hover))
                .cursor_pointer()
                .child(symbol(icon, 11., t.ink))
                .tooltip(tip(tr(label)))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    if close {
                        app.stop_editing(i, EditSlot::Inside, w, cx);
                        if let Some(p) = &mut app.details[i].preview {
                            p.closing = true;
                        }
                    } else if let Some(p) = &mut app.details[i].preview {
                        p.large = !p.large;
                    }
                    cx.notify()
                }))
        };
        let (editing, dirty, error) = match &editor {
            Some(ed) => {
                let e = ed.read(cx);
                (true, e.is_dirty(), e.error.clone())
            }
            None => (false, false, None),
        };
        let can_edit = !editing && has_text && !archive::is_inside(&path);
        let edit_path = path.clone();
        let reveal_path = path.clone();
        let menu_path = path.clone();
        let hover = t.hover;
        let mut head = row()
            .h(px(32.))
            .flex_shrink_0()
            .gap(px(5.))
            .child(
                row()
                    .id("inside-preview-title")
                    .role(Role::Button)
                    .aria_label(format!("{title} · {}", tr("Show in Its Folder")))
                    .flex_1()
                    .min_w_0()
                    .h(px(22.))
                    .px(px(4.))
                    .mx(px(-4.))
                    .gap(px(5.))
                    .rounded(theme::round(5.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(file_icon)
                    .when(dirty, |d| {
                        d.child(div().size(px(6.)).flex_shrink_0().rounded_full().bg(t.accent))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title.clone()),
                    )
                    .tooltip(tip(format!("{title}\n{}", tr("Show in Its Folder"))))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        cx.stop_propagation();
                        app.activate(i, cx);
                        app.show_file(reveal_path.clone(), false, false, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.inspector_file_menu(i, menu_path.clone(), None, w, cx);
                        }),
                    ),
            );
        if editing {
            head = head
                .child(
                    row()
                        .id("inside-cancel")
                        .role(Role::Button)
                        .aria_label(tr(if dirty { "Cancel" } else { "Done" }))
                        .h(px(21.))
                        .px(px(7.))
                        .rounded(theme::round(5.))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .text_color(t.ink)
                        .hover(|s| s.bg(look().hover))
                        .child(tr(if dirty { "Cancel" } else { "Done" }))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.stop_editing(i, EditSlot::Inside, w, cx);
                        })),
                )
                .child(
                    row()
                        .id("inside-save")
                        .role(Role::Button)
                        .aria_label(tr("Save"))
                        .h(px(21.))
                        .px(px(7.))
                        .rounded(theme::round(5.))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .bg(if dirty { t.accent_fill } else { t.pressed })
                        .text_color(if dirty { t.on_accent } else { t.soft })
                        .when(!saving, |d| {
                            d.on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.save_editing(i, EditSlot::Inside, true, w, cx);
                            }))
                        })
                        .tooltip(tip(format!("{} (⌘S)", tr("Save"))))
                        .child(tr("Save")),
                );
        } else if can_edit {
            head = head.child(
                row()
                    .id("inside-edit")
                    .role(Role::Button)
                    .aria_label(tr("Edit File"))
                    .size(px(21.))
                    .justify_center()
                    .rounded(theme::round(5.))
                    .hover(|s| s.bg(look().hover))
                    .cursor_pointer()
                    .child(symbol("pencil", 11., t.ink))
                    .tooltip(tip(tr("Edit File")))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.start_editing(i, edit_path.clone(), EditSlot::Inside, place, w, cx);
                    })),
            );
        }
        head = head
            .child(button("inside-large", icon, label, false, cx))
            .child(button("inside-close", "minus", "Close", true, cx));
        let body = if let Some(ed) = editor {
            col()
                .size_full()
                .rounded(theme::round(6.))
                .overflow_hidden()
                .bg(t.button)
                .border_1()
                .border_color(t.accent)
                .when_some(error, |d, err| {
                    d.child(
                        div()
                            .px(px(8.))
                            .py(px(4.))
                            .border_b_1()
                            .border_color(t.line)
                            .text_size(px(11.))
                            .text_color(t.danger)
                            .child(err),
                    )
                })
                .child(div().flex_1().min_h_0().w_full().child(ed))
                .into_any_element()
        } else if let Some(text) = &text {
            self.text_view((i, &scroll), text, None, place, width, cx)
                .h_full()
                .into_any_element()
        } else if let Some(pic) = &pic {
            page(pic.clone()).size_full().into_any_element()
        } else {
            let fallback = reading_done.then(|| self.picture_at(&path, 64., cx));
            col()
                .size_full()
                .items_center()
                .justify_center()
                .children(fallback)
                .into_any_element()
        };
        Some(
            col()
                .h(relative(preview_height))
                .flex_shrink_0()
                .overflow_hidden()
                .border_t_1()
                .border_color(t.line)
                .text_size(px(12.))
                .opacity((preview_height * 3.).min(1.))
                .child(head)
                .child(col().flex_1().min_h_0().overflow_hidden().child(body)),
        )
    }
}
