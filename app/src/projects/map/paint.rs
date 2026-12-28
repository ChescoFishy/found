//! The map's paper, branch lines and the path back to the first commit.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub paper: Rgba,
    lanes: [Rgba; 5],
}

impl Palette {
    pub fn new(back: Rgba) -> Self {
        let t = look();
        let paper = over(t.field, back);
        let hues = if t.dark {
            [0xb79aff, 0x50d4ba, 0xffb668, 0xff89b6]
        } else {
            [0x8655cd, 0x00897b, 0xc37010, 0xc7477e]
        };
        let [a, b, c, d] = hues.map(|h| theme::readable(rgb(h), &[back, paper], 3.));
        Self {
            paper,
            lanes: [t.accent, a, b, c, d],
        }
    }

    pub fn lane(self, n: usize) -> Rgba {
        self.lanes[n % self.lanes.len()]
    }
}

pub(super) struct Trace {
    pub chosen: Option<usize>,
    pub node: Option<usize>,
    pub path: HashSet<usize>,
    pub pulse: Option<f32>,
}

impl Trace {
    pub fn new(map: &Map, plan: &Plan, chosen: Option<usize>) -> Self {
        let node = match map.over {
            Some(Target::Node(n)) => (n < plan.nodes.len()).then_some(n),
            Some(Target::Edge(e)) => plan.edges.get(e).map(|edge| edge.to),
            None => match &map.chosen {
                Some(Pick::Node(hash)) => map.history.as_ref().and_then(|history| {
                    plan.nodes.iter().position(|n| {
                        history
                            .commits
                            .get(n.commit as usize)
                            .is_some_and(|c| c.hash == *hash)
                    })
                }),
                _ => chosen.and_then(|e| plan.edges.get(e)).map(|edge| edge.to),
            },
        };
        let mut path = HashSet::new();
        let mut next = node;
        while let Some(e) = next.and_then(|n| plan.nodes.get(n)?.incoming) {
            if !path.insert(e) {
                break;
            }
            next = plan.edges.get(e).map(|edge| edge.from);
        }
        Self {
            chosen,
            node,
            path,
            pulse: map
                .pulse
                .map(|p| (p.elapsed().as_secs_f32() / PULSE).min(1.)),
        }
    }
}

fn circle(w: &mut Window, center: Point<Pixels>, radius: f32, color: Rgba) {
    let r = px(radius);
    let bounds = Bounds::new(center - point(r, r), size(2. * r, 2. * r));
    w.paint_quad(quad(
        bounds,
        r,
        color,
        px(0.),
        color,
        BorderStyle::default(),
    ));
}

/// The dots travel with the graph. Skip every other row and column at low zoom.
fn grid(w: &mut Window, room: Bounds<Pixels>, at: (f32, f32), zoom: f32, ink: Rgba) {
    if !zoom.is_finite() || zoom <= 0. || !at.0.is_finite() || !at.1.is_finite() {
        return;
    }
    let mut step = 22. * zoom;
    while step < 15. {
        step *= 2.;
    }
    let mut y = (-at.1 * zoom).rem_euclid(step);
    while y < f32::from(room.size.height) {
        let mut x = (-at.0 * zoom).rem_euclid(step);
        while x < f32::from(room.size.width) {
            circle(w, room.origin + point(px(x), px(y)), 0.85, part(ink, 0.13));
            x += step;
        }
        y += step;
    }
}

fn along(points: &[(f32, f32)], progress: f32) -> (f32, f32) {
    let lengths = points
        .windows(2)
        .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1));
    let mut left = lengths.clone().sum::<f32>() * progress;
    for (p, len) in points.windows(2).zip(lengths) {
        if left <= len && len > 0. {
            let mix = |a: f32, b: f32| a + (b - a) * (left / len);
            return (mix(p[0].0, p[1].0), mix(p[0].1, p[1].1));
        }
        left -= len;
    }
    points[points.len() - 1]
}

pub(super) fn lines(map: &Map, plan: Arc<Plan>, colors: Palette, trace: Trace) -> Canvas<()> {
    let t = look();
    let (at, zoom) = (map.at, map.zoom);
    canvas(
        |_, _, _| {},
        move |room, _, w, _| {
            grid(w, room, at, zoom, t.soft);
            let place = |p: (f32, f32)| {
                room.origin + point(px((p.0 - at.0) * zoom), px((p.1 - at.1) * zoom))
            };
            let mut draw = |points: &[(f32, f32)], width: f32, dashes: bool, ink: Rgba| {
                let Some(&p0) = points.first() else {
                    return;
                };
                let first = place(p0);
                let (mut low, mut high) = (first, first);
                for &p in points {
                    let p = place(p);
                    low = low.min(&p);
                    high = high.max(&p);
                }
                if high.x < room.left()
                    || high.y < room.top()
                    || low.x > room.right()
                    || low.y > room.bottom()
                {
                    return;
                }
                let mut path = PathBuilder::stroke(px(width));
                if dashes {
                    path = path.dash_array(&[px(4. * zoom), px(4. * zoom)]);
                }
                if let PathStyle::Stroke(line) = &mut path.style {
                    line.line_cap = LineCap::Round;
                    line.line_join = LineJoin::Round;
                }
                path.move_to(first);
                for &p in &points[1..] {
                    path.line_to(place(p));
                }
                if let Ok(path) = path.build() {
                    w.paint_path(path, ink)
                }
            };
            let width = (2.2 * zoom).clamp(1.2, 3.5);
            for (from, to, points) in &plan.merges {
                let lit = [Some(*from), Some(*to)].contains(&trace.node);
                let ink = part(
                    colors.lane(plan.nodes[*from].lane),
                    if lit { 1. } else { 0.58 },
                );
                draw(points, width * 0.75, true, ink);
                if let [.., before, end] = points[..] {
                    let side = if before.0 > end.0 { 5. } else { -5. };
                    let tip = |y| (end.0 + side, end.1 + y);
                    draw(&[tip(-4.), end, tip(4.)], width, false, ink);
                }
            }
            // Draw the highlighted path last, above any shared segment.
            for lit in [false, true] {
                if lit && trace.path.is_empty() && trace.chosen.is_none() {
                    break;
                }
                for (n, e) in plan.edges.iter().enumerate() {
                    if (trace.path.contains(&n) || trace.chosen == Some(n)) != lit {
                        continue;
                    }
                    let hue = colors.lane(plan.nodes[e.to].lane);
                    let alpha = if lit {
                        1.
                    } else if e.away {
                        0.5
                    } else if trace.node.is_some() {
                        0.38
                    } else {
                        0.82
                    };
                    if lit {
                        draw(&e.points, width + 6., false, part(hue, 0.14));
                    }
                    draw(
                        &e.points,
                        width + f32::from(lit),
                        e.unpushed,
                        part(hue, alpha),
                    );
                }
            }
            if let (Some(node), Some(progress)) = (trace.node, trace.pulse)
                && let Some(node_data) = plan.nodes.get(node)
                && let Some(edge) = node_data.incoming
                && let Some(edge_data) = plan.edges.get(edge)
                && !edge_data.points.is_empty()
            {
                let p = place(along(&edge_data.points, progress));
                let hue = colors.lane(node_data.lane);
                circle(w, p, 8., part(hue, 0.2));
                circle(w, p, 4., hue);
                circle(w, p, 2., colors.paper);
            }
        },
    )
    .absolute()
    .size_full()
}
