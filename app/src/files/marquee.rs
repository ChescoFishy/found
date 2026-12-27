//! Selecting files by drawing a rectangle around them.
use super::*;

/// A rectangle being drawn around files, from where the button went down.
#[derive(Clone)]
pub struct Marquee {
    pane: usize,
    /// In the contents of the list, so it stays with the files while scrolling.
    from: Point<Pixels>,
    to: Point<Pixels>,
    before: HashSet<PathBuf>,
}
impl Browser {
    pub(super) fn start_marquee(&mut self, i: usize, e: &MouseDownEvent, cx: &mut Cx) {
        self.end_typing();
        let p = &mut self.panes[i];
        p.by_keys = false;
        let adds = e.modifiers.platform || e.modifiers.shift;
        if !adds {
            p.selected.clear()
        }
        if p.opts.mode != 2 {
            let from = p.within(e.position);
            let before = (*p.selected).clone();
            self.grab = Some(Grab::Marquee(Box::new(Marquee {
                pane: i,
                from,
                to: from,
                before,
            })))
        }
        self.follow(cx);
        cx.notify()
    }
    /// The pointer moved: select what the rectangle now touches.
    pub fn sweep(&mut self, m: &mut Marquee, at: Point<Pixels>) {
        let density = self.settings.density;
        let zoom = self.settings.zoom;
        let Some(p) = self.panes.get_mut(m.pane) else {
            return;
        };
        let handle = p.scroll.0.borrow().base_handle.clone();
        let bounds = handle.bounds();
        // Past an edge the files come along.
        let over = (at.y - bounds.bottom()).max(px(0.)) + (at.y - bounds.top()).min(px(0.));
        if over != px(0.) {
            let mut offset = handle.offset();
            offset.y = (offset.y - over / 3.).clamp(-handle.max_offset().y, px(0.));
            handle.set_offset(offset)
        }
        m.to = p.within(at);
        let [left, right] = [m.from.x.min(m.to.x), m.from.x.max(m.to.x)].map(f32::from);
        let [top, bottom] = [m.from.y.min(m.to.y), m.from.y.max(m.to.y)].map(f32::from);
        let hit = if p.opts.mode == 0 {
            p.grid.inside([left, top, right, bottom], p.rows.len())
        } else {
            let height = theme::row_height_at(density, zoom);
            let margin = list_margin();
            let first = ((top - margin) / height).max(0.) as usize;
            let end = ((((bottom - margin) / height).max(0.)) as usize + 1).min(p.rows.len());
            (first.min(end)..end).collect()
        };
        let mut next = m.before.clone();
        next.extend(
            hit.iter()
                .filter_map(|j| Some(p.rows.get(*j)?.path.clone())),
        );
        if next != *p.selected {
            p.cursor = hit.last().copied();
            p.anchor = hit.first().copied();
            p.selected = next.into()
        }
    }
    pub(super) fn outline(&self, i: usize) -> Option<Div> {
        let Some(Grab::Marquee(m)) = self.grab.as_ref() else {
            return None;
        };
        if m.pane != i || m.from == m.to {
            return None;
        }
        let t = look();
        let offset = self.panes[i].scroll.0.borrow().base_handle.offset();
        let fill = Rgba {
            a: 0.12,
            ..t.accent
        };
        Some(
            div()
                .absolute()
                .left(m.from.x.min(m.to.x))
                .top(m.from.y.min(m.to.y) + offset.y)
                .w((m.from.x - m.to.x).abs())
                .h((m.from.y - m.to.y).abs())
                .bg(fill)
                .border_1()
                .border_color(Rgba { a: 0.5, ..t.accent }),
        )
    }
}
impl Pane {
    /// A place in the window as one in the contents of the list.
    fn within(&self, at: Point<Pixels>) -> Point<Pixels> {
        let state = self.scroll.0.borrow();
        let handle = &state.base_handle;
        at - handle.bounds().origin - point(px(0.), handle.offset().y)
    }
}
