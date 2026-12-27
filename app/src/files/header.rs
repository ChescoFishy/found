//! The titles over the list: they sort, resize, move and hide columns.
use super::*;

impl Browser {
    pub(super) fn header(&self, i: usize, cx: &mut Cx) -> Stateful<Div> {
        let p = &self.panes[i];
        let t = look();
        let accent = t.accent;
        let titles = std::iter::once((0, 0.)).chain(p.fields.iter().copied());
        let compact = p.room() < COMPACT;
        let cells: Vec<_> = titles
            .map(|(field, width)| {
                let sorted = p.opts.sort.0 == field;
                let up = p.opts.sort.1;
                let ends = field == 3 || field == 6 || compact && field != 0;
                let title = tr(match field {
                    settings::LOCATION => "Location",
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
                        |d| d.w(px(width)).flex_shrink_0().pr(px(10.)),
                    )
                    .when(ends, |d| d.justify_end())
                    .child(
                        div()
                            .when(field == 0 || !ends, |d| d.flex_1())
                            .min_w_0()
                            .truncate()
                            .child(title),
                    )
                    .when(sorted, |d| {
                        d.child(symbol(
                            if up { "chevron.up" } else { "chevron.down" },
                            9.,
                            t.soft,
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
                                    .left(px(-6.))
                                    .top_0()
                                    .bottom_0()
                                    .w(px(9.))
                                    .cursor_ew_resize()
                                    .child(
                                        div()
                                            .absolute()
                                            .left(px(3.))
                                            .top(px(7.))
                                            .bottom(px(7.))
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
                                                width,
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
            .text_size(px(t.theme.detail_size - 1.))
            .font_family(t.theme.family)
            .font_weight(FontWeight::MEDIUM)
            .text_color(t.ink)
            .children(cells)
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
