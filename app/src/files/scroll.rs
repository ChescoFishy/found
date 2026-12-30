//! The bars at the sides of a list, which gpui leaves to each app.
use super::*;

impl Browser {
    /// A list with a scroll bar that shows while the pointer is over it.
    /// Reserves a dedicated right gutter whenever the list overflows so the
    /// thumb never covers right-aligned badges, status marks, or buttons.
    pub fn scrolled(
        &self,
        id: impl Into<ElementId>,
        mut list: UniformList,
        scroll: &UniformListScrollHandle,
        cx: &mut Cx,
    ) -> Div {
        // Or gpui scrolls it up and down when the fingers go to the side.
        list.style().restrict_scroll_to_axis = Some(true);
        let bar = self.bar(id, scroll, cx);
        let has_bar = bar.is_some();
        div()
            .group("scrolled")
            .relative()
            .size_full()
            .overflow_hidden()
            .when(has_bar, |d| d.pr(px(12.)))
            .child(list)
            .children(bar)
    }
    /// Overlay scroll bar without reserving a gutter (for views that manage
    /// their own outer margin and hit-testing geometry, such as icon grids).
    pub(super) fn scrolled_overlay(
        &self,
        id: impl Into<ElementId>,
        mut list: UniformList,
        scroll: &UniformListScrollHandle,
        cx: &mut Cx,
    ) -> Div {
        list.style().restrict_scroll_to_axis = Some(true);
        div()
            .group("scrolled")
            .relative()
            .size_full()
            .overflow_hidden()
            .child(list)
            .children(self.bar(id, scroll, cx))
    }
    /// The files as a list, with columns that can go on to the side.
    pub(super) fn scrolled_both(&self, i: usize, mut list: UniformList, cx: &mut Cx) -> Div {
        list.style().restrict_scroll_to_axis = Some(true);
        let p = &self.panes[i];
        let inside = div()
            .relative()
            .h_full()
            .flex_shrink_0()
            .map(|d| if p.is_wide() { d.w(px(p.whole)) } else { d.w_full() })
            .children(self.empty_stripes(p.rows.len()))
            .child(list);
        div()
            .group("scrolled")
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                row()
                    .id(("sideways", i))
                    .size_full()
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&p.sideways)
                    .child(inside),
            )
            .children(self.bar(("files-bar", i), &p.scroll, cx))
            .children(self.bar_below(i, cx))
    }
    fn bar_below(&self, i: usize, cx: &mut Cx) -> Option<Stateful<Div>> {
        let p = &self.panes[i];
        if !p.is_wide() {
            return None;
        }
        let (left, length) = p.thumb_below()?;
        let held = matches!(&self.grab, Some(Grab::Sideways(n, _)) if *n == i);
        Some(
            div()
                .id(("files-bar-below", i))
                .absolute()
                .bottom_0()
                .left(px(left))
                .w(px(length))
                .h(px(12.))
                .child(
                    mark(held)
                        .bottom(px(2.))
                        .h(px(if held { 8. } else { 6. }))
                        .w_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let edge = app.panes[i].sideways.bounds().left();
                        let from = f32::from(e.position.x - edge) - left;
                        app.grab = Some(Grab::Sideways(i, from));
                        cx.notify()
                    }),
                ),
        )
    }
    fn bar(
        &self,
        id: impl Into<ElementId>,
        scroll: &UniformListScrollHandle,
        cx: &mut Cx,
    ) -> Option<Stateful<Div>> {
        let same = |other: &UniformListScrollHandle| std::rc::Rc::ptr_eq(&other.0, &scroll.0);
        let held = matches!(&self.grab, Some(Grab::Scroll(other, _)) if same(other));
        let handle = scroll.clone();
        thumb(scroll).map(|(top, length)| {
            div()
                .id(id)
                .absolute()
                .right_0()
                .top(px(top))
                .h(px(length))
                .w(px(12.))
                .child(
                    mark(held)
                        .right(px(2.))
                        .w(px(if held { 8. } else { 6. }))
                        .h_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let above = handle.0.borrow().base_handle.bounds().top();
                        let from = f32::from(e.position.y - above) - top;
                        app.grab = Some(Grab::Scroll(handle.clone(), from));
                        cx.notify()
                    }),
                )
        })
    }
}
/// What shows of a bar.
fn mark(held: bool) -> Div {
    let t = look();
    div()
        .absolute()
        .rounded_full()
        .bg(if held { t.ink } else { t.faint })
        .when(!held, |d| {
            d.invisible().group_hover("scrolled", |s| s.visible())
        })
}
impl Pane {
    /// The same as `thumb`, for the list as wide as all of its columns.
    fn thumb_below(&self) -> Option<(f32, f32)> {
        let shown = f32::from(self.sideways.bounds().size.width);
        thumb_metrics(shown, self.whole, f32::from(self.sideways.offset().x))
    }
    /// The bar below was dragged from `from` in it to `x` in the window.
    pub fn scroll_sideways(&self, x: Pixels, from: f32) {
        let Some((_, length)) = self.thumb_below() else {
            return;
        };
        let bounds = self.sideways.bounds();
        let room = f32::from(bounds.size.width) - length - 4.;
        if room > 0. {
            let part = (f32::from(x - bounds.left()) - from - 2.) / room;
            let x = -self.sideways.max_offset().x * part.clamp(0., 1.);
            self.sideways.set_offset(point(x, px(0.)))
        }
    }
}
/// Where the thumb of a list is and how long, or nothing if all of it shows.
fn thumb(scroll: &UniformListScrollHandle) -> Option<(f32, f32)> {
    let state = scroll.0.borrow();
    let shown = f32::from(state.base_handle.bounds().size.height);
    let all = f32::from(state.last_item_size?.contents.height);
    thumb_metrics(shown, all, f32::from(state.base_handle.offset().y))
}
fn thumb_metrics(shown: f32, all: f32, offset: f32) -> Option<(f32, f32)> {
    if all <= shown + 1. || shown <= 40. {
        return None;
    }
    let max_len = (shown - 6.).max(28.);
    let length = (shown * shown / all).clamp(28., max_len);
    let part = (-offset / (all - shown)).clamp(0., 1.);
    Some((part * (shown - length - 4.) + 2., length))
}
pub fn scroll_to(scroll: &UniformListScrollHandle, y: Pixels, from: f32) {
    let Some((_, length)) = thumb(scroll) else {
        return;
    };
    let handle = scroll.0.borrow().base_handle.clone();
    let bounds = handle.bounds();
    let room = f32::from(bounds.size.height) - length - 4.;
    if room <= 0. {
        return;
    }
    let part = (f32::from(y - bounds.top()) - from - 2.) / room;
    let mut offset = handle.offset();
    offset.y = -handle.max_offset().y * part.clamp(0., 1.);
    handle.set_offset(offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn thumb_never_inverts_or_overflows_on_small_overflows() {
        assert!(thumb_metrics(400., 400., 0.).is_none());
        assert!(thumb_metrics(40., 800., 0.).is_none());
        let (top0, len) = thumb_metrics(400., 402., 0.).unwrap();
        let (top1, len1) = thumb_metrics(400., 402., -2.).unwrap();
        assert_eq!(len, len1);
        assert!(len <= 400. - 6.);
        assert!(top1 > top0);
        assert!(top1 + len <= 400. - 2. + 1e-4);
    }
}
