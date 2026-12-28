//! A reference beside the query. Keep the field focused so typing goes straight
//! back to results, even in the middle of completing a filter.
use super::*;

// Title, literal query to type, and what it matches. Translate the examples
// too, since the parser understands both languages.
const TIPS: &[(&str, &str, &str)] = &[
    (
        "Name",
        "garden plan",
        "Find both words anywhere in a file or folder name, in any order.",
    ),
    (
        "Name phrase",
        "\"garden plan\"",
        "Keep words together in the name. Quote \"today\" to skip date matching.",
    ),
    (
        "Inside files",
        "text:garden",
        "Search plain text in local files up to 64 MiB. Found skips links and files that look binary.",
    ),
    (
        "Text phrase",
        "text:\"rose garden\"",
        "Find the whole phrase. Only letters A–Z match either case. Repeat text: to require more terms.",
    ),
    (
        "Combine filters",
        "text:garden ext:txt",
        "Separate filters with spaces to find .txt files containing garden.",
    ),
    (
        "Kind",
        "kind:image,video",
        "Use commas for alternatives. Other kinds are audio, document, archive, code and folder.",
    ),
    (
        "Extension",
        "ext:jpg,png",
        "Find JPG or PNG files. Use *.png for PNG files alone.",
    ),
    (
        "Folder",
        "folder:photos",
        "Search inside subfolders whose names contain photos. Use folder: alone to find folders.",
    ),
    (
        "Size",
        "size:>10mb <1gb",
        "Files over 10 MB and under 1 GB. Compare with <, <=, =, >= or >. Try >10mb for short.",
    ),
    (
        "Date Modified",
        "date:week",
        "Use today, week, month or year for the last 24 hours, 7, 30 or 365 days.",
    ),
    (
        "Date or name",
        "today",
        "Typing today or week by itself also finds names containing that word.",
    ),
    (
        "Last Opened",
        "opened:month",
        "Accessed in the last 30 days. You can also use today, week or year.",
    ),
    (
        "Times Opened",
        "opens:3",
        "Opened at least 3 times in Found. Use opened:most for at least once.",
    ),
];

impl Browser {
    fn toggle_tips(&mut self, cx: &mut Cx) {
        self.edit.search_tips = self.edit.search_tips.is_none().then(ScrollHandle::new);
        cx.notify()
    }

    pub(super) fn tips_key(&mut self, k: &Keystroke, cx: &mut Cx) -> bool {
        if k.key == "/" && k.modifiers == Modifiers::command() {
            self.toggle_tips(cx);
            return true;
        }
        let Some(scroll) = &self.edit.search_tips else {
            return false;
        };
        if k.key == "escape" {
            self.toggle_tips(cx);
            return true;
        }
        if k.modifiers.modified() {
            return false;
        }
        let mut offset = scroll.offset();
        let page = scroll.bounds().size.height;
        let bottom = -scroll.max_offset().y;
        offset.y = match k.key.as_str() {
            "up" => offset.y + px(48.),
            "down" => offset.y - px(48.),
            "pageup" => offset.y + page,
            "pagedown" => offset.y - page,
            _ => return false,
        }
        .clamp(bottom, px(0.));
        scroll.set_offset(offset);
        cx.notify();
        true
    }

    pub(super) fn tips_button(&self, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let open = self.edit.search_tips.is_some();
        let title = if open { tr("Done") } else { tr("Search Tips") };
        let key = if open { "esc" } else { "⌘/" };
        let width = self.pane().room();
        let hover = t.pressed;
        row()
            .id("search-tips")
            .role(Role::Button)
            .aria_label(title.clone())
            .aria_expanded(open)
            .tooltip(tip(format!("{title}  {key}")))
            .h(px(20.))
            .px(px(6.))
            .gap(px(5.))
            .flex_shrink_0()
            .whitespace_nowrap()
            .rounded(theme::pill())
            .bg(t.button)
            .hover(move |s| s.bg(hover))
            .child(symbol(
                if open {
                    "chevron.left"
                } else {
                    "questionmark.circle"
                },
                12.,
                t.ink,
            ))
            .when(open || width >= 320., |d| d.child(title))
            .when(open || width >= 600., |d| {
                d.child(div().text_color(t.soft).child(key))
            })
            .on_click(cx.listener(|app, _, _, cx| app.toggle_tips(cx)))
    }

    pub fn search_tips(&self, i: usize, w: &Window, cx: &mut Cx) -> Option<Div> {
        if self.panel != "Find" || self.active != i {
            return None;
        }
        let scroll = self.edit.search_tips.as_ref()?;
        let t = look();
        let width = self.panes[i].room();
        let wide = width >= 700.;
        let narrow = width < 460.;
        let rows = TIPS
            .iter()
            .enumerate()
            .map(|(n, &(name, example, detail))| {
                let name = tr(name);
                let example = tr(example);
                let detail = tr(detail);
                let label = div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(wide, |d| d.w(px(140.)))
                    .child(name.clone());
                let query = div().font_family(theme::MONO).child(example.clone());
                let meaning = div()
                    .text_color(t.soft)
                    .when(!narrow, |d| d.flex_1().min_w_0())
                    .child(detail.clone());
                div()
                    .id(("search-tip", n))
                    .role(Role::ListItem)
                    .aria_label(format!("{name}. {example}. {detail}"))
                    .flex()
                    .flex_shrink_0()
                    .when(narrow, |d| d.flex_col())
                    .when(!narrow, |d| d.items_center().gap(px(16.)))
                    .py(px(8.))
                    .when(n > 0, |d| d.border_t_1().border_color(t.divider))
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .when(!wide, |d| d.flex_col())
                            .when(!narrow, |d| d.w(px(if wide { 320. } else { 180. })))
                            .child(label)
                            .child(query),
                    )
                    .child(meaning)
            });
        Some(
            col().size_full().children(self.search_bar(i, w, cx)).child(
                col()
                    .id("search-tip-list")
                    .role(Role::List)
                    .aria_label(tr("Search Tips"))
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .px(px(if narrow { 12. } else { 20. }))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(rows),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn examples_work_in_both_languages() {
        let es = locale::spanish();
        for &(title, example, detail) in TIPS {
            for key in [title, example, detail] {
                assert!(es.contains_key(key), "Missing translation for {key}");
            }
            for raw in [example, &es[example]] {
                let q = engine::Query::parse(raw, 0);
                let day = 86_400_000;
                let correct = match title {
                    "Name" => q.words.len() == 2,
                    "Name phrase" => q.words.len() == 1 && q.words[0].contains(' '),
                    "Inside files" | "Text phrase" => q.texts.len() == 1,
                    "Combine filters" => q.texts.len() == 1 && q.exts == ["txt"],
                    "Kind" => q.kinds == [FileKind::Image, FileKind::Video],
                    "Extension" => q.exts == ["jpg", "png"],
                    "Folder" => q.within.len() == 1,
                    "Size" => {
                        q.sizes.len() == 2
                            && q.sizes[0].op == SizeOp::Gt
                            && q.sizes[1].op == SizeOp::Lt
                    }
                    "Date Modified" => q.min_modified_ms == Some(-7 * day),
                    "Date or name" => q.dated == [(raw.to_owned(), -day)],
                    "Last Opened" => q.min_accessed_ms == Some(-30 * day),
                    "Times Opened" => q.min_opens == Some(3),
                    _ => panic!("Unchecked example {raw}"),
                };
                assert!(correct, "{raw} parsed as {q:?}");
                if !title.starts_with("Name") {
                    assert!(q.words.is_empty(), "Unexpected name term in {raw}");
                }
            }
        }
    }
}
