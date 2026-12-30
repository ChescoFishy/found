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
            let slots = p.find.project_slots.as_deref();
            let hit = list_hit(
                top,
                bottom,
                list_margin(),
                theme::row_height_at(density, zoom),
                slots.map_or(p.rows.len(), Vec::len),
            );
            if let Some(slots) = slots {
                hit.into_iter()
                    .filter_map(|j| match slots[j] {
                        projects::ProjectListItem::Row(row) => Some(row),
                        projects::ProjectListItem::Group { .. } => None,
                    })
                    .collect()
            } else {
                hit
            }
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
        let p = &self.panes[i];
        let mut offset = p.scroll.0.borrow().base_handle.offset();
        if p.opts.mode == 1 {
            offset.x = p.sideways.offset().x
        }
        let fill = Rgba {
            a: 0.12,
            ..t.accent
        };
        Some(
            div()
                .absolute()
                .left(m.from.x.min(m.to.x) + offset.x)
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

fn list_hit(top: f32, bottom: f32, margin: f32, height: f32, count: usize) -> Vec<usize> {
    if count == 0 || height <= 0. || bottom <= margin {
        return Vec::new();
    }
    let first = ((top - margin) / height).max(0.) as usize;
    let end = (((bottom - margin) / height).ceil().max(0.) as usize).min(count);
    (first.min(end)..end).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn list_marquee_ignores_top_margin_and_exact_row_boundaries() {
        assert!(list_hit(0., 4., 4., 28., 10).is_empty());
        assert!(list_hit(1., 3., 4., 28., 10).is_empty());
        assert_eq!(list_hit(2., 5., 4., 28., 10), vec![0]);
        assert_eq!(list_hit(4., 32., 4., 28., 10), vec![0]);
        assert_eq!(list_hit(4., 32.5, 4., 28., 10), vec![0, 1]);
        assert!(list_hit(400., 500., 4., 28., 10).is_empty());
        assert!(list_hit(10., 40., 4., 28., 0).is_empty());
    }
}
