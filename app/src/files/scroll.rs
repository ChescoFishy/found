//! The bar at the side of a list, which gpui leaves to each app.
use super::*;

impl Browser {
    /// A list with a scroll bar that shows while the pointer is over it.
    pub fn scrolled(
        &self,
        id: impl Into<ElementId>,
        mut list: UniformList,
        scroll: &UniformListScrollHandle,
        cx: &mut Cx,
    ) -> Div {
        // Or gpui scrolls it up and down when the fingers go to the side.
        list.style().restrict_scroll_to_axis = Some(true);
        let t = look();
        let same = |other: &UniformListScrollHandle| std::rc::Rc::ptr_eq(&other.0, &scroll.0);
        let held = matches!(&self.grab, Some(Grab::Scroll(other, _)) if same(other));
        let handle = scroll.clone();
        let thumb = thumb(scroll).map(|(top, length)| {
            div()
                .id(id)
                .absolute()
                .right_0()
                .top(px(top))
                .h(px(length))
                .w(px(12.))
                .child(
                    div()
                        .absolute()
                        .right(px(2.))
                        .w(px(if held { 9. } else { 7. }))
                        .h_full()
                        .rounded_full()
                        .bg(if held { t.ink } else { t.faint })
                        .when(!held, |d| {
                            d.invisible().group_hover("scrolled", |s| s.visible())
                        }),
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
        });
        div()
            .group("scrolled")
            .relative()
            .size_full()
            .child(list)
            .children(thumb)
    }
}
/// Where the thumb of a list is and how long, or nothing if all of it shows.
fn thumb(scroll: &UniformListScrollHandle) -> Option<(f32, f32)> {
    let state = scroll.0.borrow();
    let shown = f32::from(state.base_handle.bounds().size.height);
    let all = f32::from(state.last_item_size?.contents.height);
    if all <= shown + 1. || shown <= 40. {
        return None;
    }
    let length = (shown * shown / all).max(28.);
    let part = -f32::from(state.base_handle.offset().y) / (all - shown);
    Some((part.clamp(0., 1.) * (shown - length - 4.) + 2., length))
}
pub fn scroll_to(scroll: &UniformListScrollHandle, y: Pixels, from: f32) {
    let Some((_, length)) = thumb(scroll) else {
        return;
    };
    let handle = scroll.0.borrow().base_handle.clone();
    let bounds = handle.bounds();
    let room = f32::from(bounds.size.height) - length - 4.;
    let part = (f32::from(y - bounds.top()) - from - 2.) / room;
    let mut offset = handle.offset();
    offset.y = -handle.max_offset().y * part.clamp(0., 1.);
    handle.set_offset(offset)
}
