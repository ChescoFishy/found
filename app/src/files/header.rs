//! The titles over the list: they sort, resize, move and hide columns.
use super::*;

impl Browser {
    pub(super) fn header(&self, i: usize, cx: &mut Cx) -> Stateful<Div> {
        let p = &self.panes[i];
        let t = look();
        let accent = t.accent;
        let table = t.theme.chrome.table;
        let titles = std::iter::once((0, 0.)).chain(p.fields.iter().copied());
        let compact = p.room() < COMPACT;
        let cells: Vec<_> = titles
            .map(|(field, width)| {
                let sorted = p.opts.sort.0 == field && !p.shows_best_first();
                let up = p.opts.sort.1;
                let ends = !table && (field == 3 || field == 6 || compact && field != 0);
                let title = tr(match field {
                    settings::LOCATION => "Location",
                    BRANCH => "Branch",
                    CHANGES => "Changes",
                    1 if compact => "Modified",
                    field => FIELDS[field],
                });
                let at = p.opts.columns.iter().position(|c| c.field == field);
                row()
                    .id(("header", field))
                    .role(Role::ColumnHeader)
                    .aria_label(title.clone())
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
                    .child(
                        div()
                            .when(table && (field == 0 || !ends), |d| d.flex_1())
                            .min_w_0()
                            .truncate()
                            .child(theme::heading(title, t.theme.family)),
                    )
                    .when(sorted, |d| {
                        d.child(symbol(
                            if up { "chevron.up" } else { "chevron.down" },
                            9.,
                            if table { t.tool_ink(true) } else { t.soft },
                        ))
                    })
                    .when(field < FIELDS.len(), |d| {
                        d.on_click(cx.listener(move |app, _, w, cx| {
                            app.activate(i, cx);
                            app.run(FIELDS[field], w, cx)
                        }))
                    })
                    .when_some(at.filter(|_| !compact), |d, at| {
                        d.on_drag(ColumnDrag(field), |d, _, _, cx| cx.new(|_| d.clone()))
                            .drag_over::<ColumnDrag>(move |s, _, _, _| {
                                s.border_l_2().border_color(accent)
                            })
                            .on_drop(cx.listener(move |app, from: &ColumnDrag, _, cx| {
                                app.activate(i, cx);
                                app.change_view(cx, |o| {
                                    // Split panes can have different column orders.
                                    let Some(from) =
                                        o.columns.iter().position(|c| c.field == from.0)
                                    else {
                                        return;
                                    };
                                    let end = from.max(at);
                                    let start = from.min(at);
                                    if from < at {
                                        o.columns[start..=end].rotate_left(1)
                                    } else {
                                        o.columns[start..=end].rotate_right(1)
                                    }
                                })
                            }))
                            .child(
                                div()
                                    .id("edge")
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
                                            app.grab = Some(Grab::Column(
                                                at,
                                                f32::from(e.position.x),
                                                app.panes[i].opts.columns[at].width,
                                            ))
                                        }),
                                    ),
                            )
                    })
            })
            .collect();
        row()
            .id("headers")
            .h(px(30.))
            .flex_shrink_0()
            .pl(px(28.))
            .pr(px(14.))
            .border_b_1()
            .border_color(t.divider)
            .text_size(px(theme::heading_size(t.theme.detail_size - 1.)))
            .font_family(t.theme.family)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.ink)
            .when(table, |d| {
                d.h(px(28.))
                    .pt(px(1.))
                    .pl(px(49.))
                    .pr(px(11.))
                    .bg(t.toolbar_base())
                    .text_size(px(theme::heading_size(11.)))
            })
            .children(cells)
            .when(table, |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(10.))
                        .w(px(1.))
                        .h(px(16.))
                        .bg(t.divider),
                )
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.activate(i, cx);
                    let mut m = context::Choices::default();
                    let mut columns = app.pane().opts.columns;
                    columns.sort_by_key(|c| c.field);
                    for c in columns {
                        let title = tr(FIELDS[c.field]);
                        m.line(title, true, Some(c.on), None, move |app, _, cx| {
                            app.change_view(cx, |o| o.toggle(c.field))
                        });
                    }
                    m.open(w, cx)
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
