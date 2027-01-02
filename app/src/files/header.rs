//! The titles over the list: they sort, resize, move and hide columns.
use super::*;

impl Browser {
    pub(super) fn header(&self, i: usize, cx: &mut Cx) -> Stateful<Div> {
        let p = &self.panes[i];
        let t = look();
        let accent = t.accent;
        let hover = t.hover;
        let table = t.theme.chrome.table;
        let titles = std::iter::once((0, 0.)).chain(p.fields.iter().copied());
        let mut last = None;
        let cells: Vec<_> = titles
            .map(|(field, width)| {
                let before = last.replace(field);
                let sorted = p.sorted_by().is_some_and(|(by, _)| by == field);
                let up = p.sorted_by().is_some_and(|(_, up)| up);
                let ends = !table && (field == 3 || field == 6);
                let title = tr(settings::title(field));
                let compact = field == CHANGES && width < 45.;
                let sortable = field < FIELDS.len() || p.find.projects;
                let hint = if sorted {
                    locale::trf(
                        if up {
                            "%@, ascending. Click to reverse."
                        } else {
                            "%@, descending. Click to reverse."
                        },
                        &[&title],
                    )
                } else if sortable {
                    locale::trf("Sort by %@", &[&title])
                } else {
                    title.clone()
                };
                let at = p.list_columns().iter().position(|c| c.field == field);
                row()
                    .id(("header", field))
                    .role(Role::ColumnHeader)
                    .aria_label(title.clone())
                    .tooltip(tip(hint))
                    .relative()
                    .h_full()
                    .gap(px(4.))
                    .when_else(
                        field == 0,
                        |d| d.flex_1().min_w_0().pl(px(4.)).pr(px(10.)),
                        |d| d.w(px(width)).flex_shrink_0().pr(px(ending(table, ends))),
                    )
                    .when(table, |d| {
                        d.pl(px(6.)).pr(px(4.)).when_else(
                            sorted,
                            |d| {
                                d.font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.tool_ink(true))
                            },
                            |d| d.font_weight(FontWeight::NORMAL).text_color(t.soft),
                        )
                    })
                    // The one that sorts leads, and its arrow stays next to it.
                    .when(!table && !sorted, |d| d.text_color(t.soft))
                    // Before a title that ends its column, to leave it there.
                    .when(ends, |d| d.flex_row_reverse())
                    .when_else(
                        compact,
                        |d| {
                            d.when(!sorted, |d| {
                                d.child(symbol(projects::UNCOMMITTED, 10., t.soft))
                            })
                        },
                        |d| {
                            d.child(
                                div()
                                    .when(table && (field == 0 || !ends), |d| d.flex_1())
                                    .min_w_0()
                                    .truncate()
                                    .child(theme::heading(title.clone(), t.theme.family)),
                            )
                        },
                    )
                    .when(sorted, |d| {
                        d.child(symbol(
                            if up { "chevron.up" } else { "chevron.down" },
                            9.,
                            if table { t.tool_ink(true) } else { t.soft },
                        ))
                    })
                    .when(sortable, |d| {
                        d.hover(move |s| s.bg(hover))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.activate(i, cx);
                                app.run(settings::title(field), w, cx)
                            }))
                    })
                    .when_some(at, |d, at| {
                        d.on_drag(ColumnDrag(field), |d, _, _, cx| cx.new(|_| d.clone()))
                            .drag_over::<ColumnDrag>(move |s, _, _, _| {
                                s.border_l_2().border_color(accent)
                            })
                            .on_drop(cx.listener(move |app, from: &ColumnDrag, _, cx| {
                                app.activate(i, cx);
                                app.change_columns(cx, |all| settings::move_column(all, from.0, at))
                            }))
                    })
                    .children(before.map(|before| self.edge(i, before, cx)))
            })
            .collect();
        let titles = row()
            .relative()
            .h_full()
            .flex_shrink_0()
            .map(|d| {
                if p.is_wide() {
                    d.w(px(p.whole))
                } else {
                    d.w_full()
                }
            })
            .pr(px(14.))
            .when(table, |d| d.pt(px(1.)).pr(px(11.)))
            // Keep the name and each resize handle aligned with the rows.
            .child(
                row()
                    .w(px(if table { 49. } else { 28. }))
                    .justify_center()
                    .flex_shrink_0()
                    .child(
                        row()
                            .id(("list-columns", i))
                            .role(Role::Button)
                            .aria_label(tr("List Columns"))
                            .tooltip(tip(tr("Choose columns to show")))
                            .size(px(22.))
                            .justify_center()
                            .rounded(theme::round(5.))
                            .child(symbol("tablecells", 12., t.soft))
                            .on_click(cx.listener(move |app, _, w, cx| app.column_menu(i, w, cx)))
                            .highlight(rgba(0), hover, false),
                    ),
            )
            .children(cells)
            // The last column ends somewhere too, with nothing or a gap after it.
            .children(last.filter(|field| *field != 0).map(|field| {
                div().relative().h_full().flex_shrink_0().child(self.edge(i, field, cx))
            }))
            .child(div().w(px(p.spare)).flex_shrink_0());
        row()
            .id("headers")
            .h(px(30.))
            .flex_shrink_0()
            // The same as the list below, so that one takes the other along.
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&p.sideways)
            .border_b_1()
            .border_color(t.divider)
            .text_size(px(theme::heading_size(t.theme.detail_size - 1.)))
            .font_family(t.theme.family)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.ink)
            .when(table, |d| {
                d.h(px(28.))
                    .bg(t.toolbar_base())
                    .text_size(px(theme::heading_size(11.)))
            })
            .child(titles)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.column_menu(i, w, cx)
                }),
            )
    }
    fn column_menu(&mut self, i: usize, w: &Window, cx: &mut Cx) {
        self.activate(i, cx);
        let mut m = context::Choices::default();
        let mut columns = self.pane().list_columns().to_vec();
        // What only projects have comes first.
        columns.sort_by_key(|c| {
            (
                c.field < FIELDS.len(),
                c.field == settings::LOCATION,
                c.field,
            )
        });
        for c in columns {
            let title = tr(settings::title(c.field));
            m.line(title, true, Some(c.on), None, move |app, _, cx| {
                app.change_columns(cx, |all| settings::toggle(all, c.field))
            });
        }
        if self.pane().find.projects {
            m.rule().command(self, settings::PROJECT_ORDER);
        }
        m.open(w, cx)
    }
    /// The line where the column of `field` ends. It takes that column along
    /// and no other: those after it move over as wide as they are.
    fn edge(&self, i: usize, field: usize, cx: &mut Cx) -> impl IntoElement {
        let t = look();
        let table = t.theme.chrome.table;
        div()
            .id(("edge", field))
            .absolute()
            .left(px(if table { -6. } else { -9. }))
            .top_0()
            .bottom_0()
            .w(px(9.))
            .cursor_ew_resize()
            .child(
                div()
                    .absolute()
                    .left(px(if table { 6. } else { 3. }))
                    .top(px(if table { 6. } else { 7. }))
                    .bottom(px(if table { 5. } else { 7. }))
                    .w(px(1.))
                    .bg(t.divider),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    app.activate(i, cx);
                    let p = &app.panes[i];
                    let (from, width) = (f32::from(e.position.x), p.width_of(field));
                    app.grab = Some(Grab::Column(i, p.find.projects, field, from, width))
                }),
            )
    }
}
#[derive(Clone)]
struct ColumnDrag(usize);
impl Render for ColumnDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = look();
        div().size(px(10.)).rounded_full().bg(t.accent)
    }
}
