//! What is seen of a file while it is deleted, moved or copied. Its row fades where it is, or, if
//! someone chose so, its icon goes to the Trash as in Finder: if that is on show
//! in the sidebar, and otherwise it shrinks away where it was. The files
//! themselves are gone by then: nothing waits for this. What is moved fades out
//! where it was and in where it went, and a folder that got something without
//! being open glows for a moment.
use super::*;
use icons::Still;
use operations::{Outcome, Work};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

/// As many as the eye can follow. The others just go.
const MOST: usize = 24;
/// How long all of them together take to set off.
const APART: f32 = 140.;
const FLIGHT: f32 = 380.;
const SHRINK: f32 = 220.;
/// Done about when the list without the row is there.
const FADE: f32 = 110.;
/// How long something new takes to be all there.
const COME: f32 = 240.;
/// How long a folder shows that something went into it.
const GLOW: f32 = 420.;
/// How large an icon still is where it ends.
const LAST: f32 = 0.25;

/// A picture on the screen, and where.
#[derive(Clone)]
pub struct Spot {
    at: Bounds<Pixels>,
    still: Still,
}
pub type Spots = HashMap<PathBuf, Spot>;
struct Ghost {
    spot: Spot,
    /// The middle of the Trash, for what goes there.
    to: Option<Point<Pixels>>,
    since: Instant,
    wait: f32,
}
#[derive(Default)]
pub struct Vanish {
    /// Where what could be deleted was last drawn.
    spots: Rc<RefCell<Spots>>,
    bin: Rc<Cell<Option<Point<Pixels>>>>,
    ghosts: Vec<Ghost>,
    /// Rows to leave empty until the list has been read again.
    hidden: HashMap<PathBuf, Hidden>,
    /// Rows that fade in, once they are in the list.
    coming: HashMap<PathBuf, Coming>,
    /// Folders that got something, and when.
    got: HashMap<PathBuf, Instant>,
}
struct Coming {
    /// Not waited for any longer than this.
    until: Instant,
    /// When it was first drawn.
    began: Cell<Option<Instant>>,
}
struct Hidden {
    until: Instant,
    /// When the row began to fade. Without it, it is empty at once.
    fades: Option<Instant>,
}
impl Vanish {
    /// Called before each drawing, which notes all places anew.
    pub fn begin(&mut self) {
        self.spots.borrow_mut().clear();
        self.bin.set(None);
        let now = Instant::now();
        self.hidden.retain(|_, row| row.until > now);
        if theme::is_still() {
            self.coming.clear();
            self.got.clear();
            return;
        }
        self.coming.retain(|_, row| match row.began.get() {
            Some(began) => way(now - began, COME) < 1.,
            None => row.until > now,
        });
        self.got.retain(|_, since| way(now - *since, GLOW) < 1.)
    }
    /// Notes where a picture is drawn, as far as it can be seen.
    pub fn spot(&self, path: &Path, still: Still) -> Canvas<()> {
        let (spots, path) = (self.spots.clone(), path.to_owned());
        canvas(
            move |at, w, _| {
                if w.content_mask().bounds.contains(&at.center()) {
                    spots.borrow_mut().insert(path, Spot { at, still });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
    /// Notes where the Trash is.
    pub fn bin(&self) -> Canvas<()> {
        let bin = self.bin.clone();
        canvas(
            move |place, w, _| {
                if w.content_mask().bounds.contains(&place.center()) {
                    bin.set(Some(place.center()))
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
    /// Where these are now, to be asked before they are deleted.
    pub fn seen<'a>(&self, paths: impl IntoIterator<Item = &'a PathBuf>) -> Spots {
        let spots = self.spots.borrow();
        if spots.is_empty() {
            return Spots::default();
        }
        let found = paths.into_iter().filter_map(|path| Some((path.clone(), spots.get(path)?.clone())));
        found.collect()
    }
    /// These are gone. Rows stay empty for so long, or until something else is
    /// done: that could bring a file of the same name.
    pub fn leave(&mut self, spots: Spots, to_bin: bool, flies: bool, hidden: Duration) {
        let since = Instant::now();
        let row = |fades| Hidden { until: since + hidden, fades };
        if !flies {
            let all = spots.into_keys().map(|path| (path, row(Some(since))));
            return self.hidden.extend(all);
        }
        let to = self.bin.get().filter(|_| to_bin);
        let mut all: Vec<_> = spots.into_iter().collect();
        // From the top, one after the other.
        let order = |spot: &Spot| (f32::from(spot.at.top()), f32::from(spot.at.left()));
        all.sort_by(|(_, a), (_, b)| {
            let ((ay, ax), (by, bx)) = (order(a), order(b));
            ay.total_cmp(&by).then(ax.total_cmp(&bx))
        });
        self.hidden.extend(all.iter().map(|(path, _)| (path.clone(), row(None))));
        all.truncate(MOST);
        let step = (APART / all.len().max(1) as f32).min(30.);
        self.ghosts.extend(all.into_iter().enumerate().map(|(n, (_, spot))| Ghost {
            spot,
            to,
            since,
            wait: n as f32 * step,
        }))
    }
    /// These went elsewhere, and their rows fade until they are read again.
    fn depart(&mut self, paths: impl IntoIterator<Item = PathBuf>, hidden: Duration) {
        let since = Instant::now();
        let until = since + hidden;
        let row = |path| (path, Hidden { until, fades: Some(since) });
        self.hidden.extend(paths.into_iter().map(row))
    }
    /// These will be in a list that is on show.
    fn come(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        let until = Instant::now() + Duration::from_millis(1500);
        for path in paths {
            self.hidden.remove(&path);
            self.coming.insert(path, Coming { until, began: Cell::default() });
        }
    }
    /// How much of a row shows, if it is one that goes or comes.
    pub fn opacity_of(&self, path: &Path) -> Option<f32> {
        if self.hidden.is_empty() && self.coming.is_empty() {
            return None;
        }
        if let Some(row) = self.hidden.get(path) {
            return Some(row.fades.map_or(0., |since| faded(since.elapsed())));
        }
        let row = self.coming.get(path)?;
        let began = row.began.get().unwrap_or_else(Instant::now);
        row.began.set(Some(began));
        Some(way(began.elapsed(), COME))
    }
    /// How much a folder still glows from what went into it.
    pub fn glow_of(&self, path: &Path) -> Option<f32> {
        let since = self.got.get(path)?;
        Some(1. - way(since.elapsed(), GLOW))
    }
    /// What comes next can put something in the same place.
    pub fn show_all(&mut self) {
        self.hidden.clear()
    }
    /// The icons on their way, over everything else in the window.
    pub fn view(&mut self, w: &Window) -> Option<Div> {
        if theme::is_still() {
            self.ghosts.clear();
            self.hidden.clear();
            return None;
        }
        let fades = |row: &Hidden| row.fades.is_some_and(|since| faded(since.elapsed()) > 0.);
        if self.hidden.values().any(fades) || !self.coming.is_empty() || !self.got.is_empty() {
            w.request_animation_frame()
        }
        if self.ghosts.is_empty() {
            return None;
        }
        let now = Instant::now();
        let mut shown = vec![];
        self.ghosts.retain(|ghost| {
            let ms = now.duration_since(ghost.since).as_secs_f32() * 1000. - ghost.wait;
            let Some(pose) = pose(ghost.spot.at, ghost.to, ms.max(0.)) else {
                return false;
            };
            shown.push(
                ghost
                    .spot
                    .still
                    .show(pose.at.size.width.into())
                    .absolute()
                    .left(pose.at.left())
                    .top(pose.at.top())
                    .opacity(pose.opacity),
            );
            true
        });
        w.request_animation_frame();
        Some(div().absolute().inset_0().overflow_hidden().children(shown))
    }
}
struct Pose {
    at: Bounds<Pixels>,
    opacity: f32,
}
/// How far along something is that takes `ms` in all.
fn way(since: Duration, ms: f32) -> f32 {
    (since.as_secs_f32() * 1000. / ms).min(1.)
}
/// What is left of a row that began to fade so long ago.
fn faded(since: Duration) -> f32 {
    1. - way(since, FADE)
}
/// Where an icon is `ms` after it set off, or nothing once it has arrived.
fn pose(from: Bounds<Pixels>, to: Option<Point<Pixels>>, ms: f32) -> Option<Pose> {
    let part = ms / if to.is_some() { FLIGHT } else { SHRINK };
    if part >= 1. {
        return None;
    }
    // Sets off gently and is fastest in the middle.
    let way = part * part * (3. - 2. * part);
    let scale = 1. - (1. - LAST) * way;
    let (middle, opacity) = match to {
        Some(to) => {
            let start = from.center();
            let flat = start + (to - start) * way;
            // Thrown rather than pulled: a low arc, higher for a longer way.
            let far = f32::from((to - start).x).hypot(f32::from((to - start).y));
            let up = (far * 0.12).min(60.) * 4. * way * (1. - way);
            let fades = ((1. - part) / 0.25).min(1.);
            (flat - point(px(0.), px(up)), fades)
        }
        None => (from.center(), 1. - way),
    };
    let shown = size(from.size.width * scale, from.size.height * scale);
    Some(Pose {
        at: Bounds::centered_at(middle, shown),
        opacity,
    })
}

impl Browser {
    /// The picture of a row, which is remembered if the row could be deleted.
    pub fn noted(&mut self, picture: Div, e: &Entry, side: f32, cx: &mut Cx) -> Div {
        match self.still(e, side, cx) {
            Some(still) => picture.relative().child(self.vanish.spot(&e.path, still)),
            None => picture,
        }
    }
    /// Files were put somewhere. Shows it wherever this window has them, or the
    /// folder they went to; `hidden` is how long it may take to read a folder.
    pub fn show_placed(&mut self, work: &Work, out: &Outcome, hidden: Duration, cx: &mut Cx) {
        if self.page.is_some() || !work.places() || out.made.is_empty() {
            return;
        }
        let mut open = HashSet::new();
        for p in &self.panes {
            let columns = p.before.iter().chain(&p.after).map(|l| &l.path);
            open.extend(p.expanded.iter().chain(columns).cloned());
            open.insert(p.path().to_owned());
        }
        let is_open = |path: &Path| path.parent().is_some_and(|dir| open.contains(dir));
        let mut new: HashSet<_> = out.made.iter().filter(|p| is_open(p)).cloned().collect();
        // What the list has already must not blink.
        for p in &self.panes {
            if new.is_empty() {
                break;
            }
            let columns = p.before.iter().chain(&p.after).flat_map(|l| l.rows.iter());
            for e in p.rows.iter().chain(columns) {
                new.remove(&e.path);
            }
        }
        let gone = out.moved.iter().map(|(from, _)| from).filter(|p| is_open(p));
        self.vanish.depart(gone.cloned(), hidden);
        self.vanish.come(new);
        let into = out.made.iter().filter_map(|p| p.parent()).collect::<HashSet<_>>();
        let into = into.into_iter().filter(|dir| !open.contains(*dir));
        let now = Instant::now();
        self.vanish.got.extend(into.map(|dir| (dir.to_owned(), now)));
        cx.notify()
    }
    /// The folder of a project is gone. Show that, if its row is on show.
    pub fn project_left(&mut self, root: &Path, to_bin: bool, cx: &mut Cx) {
        let spots = self.vanish.seen([&root.to_owned()]);
        // Until the list knows, which takes Git a moment.
        let flies = self.deleted_fly();
        self.vanish.leave(spots, to_bin, flies, Duration::from_millis(1500));
        cx.notify()
    }
    /// Nothing flies with less motion.
    pub fn deleted_fly(&self) -> bool {
        self.settings.fly && theme::moves()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn icon() -> Bounds<Pixels> {
        Bounds::new(point(px(400.), px(300.)), size(px(16.), px(16.)))
    }
    #[::core::prelude::v1::test]
    fn an_icon_ends_in_the_trash() {
        let bin = point(px(20.), px(500.));
        let at = |ms| pose(icon(), Some(bin), ms);
        let first = at(0.).unwrap();
        assert!(first.at == icon() && first.opacity == 1.);
        let last = at(FLIGHT - 0.5).unwrap();
        assert!((last.at.center().x - bin.x).abs() < px(1.));
        assert!((last.at.center().y - bin.y).abs() < px(1.));
        assert!(last.opacity < 0.01 && last.at.size.width < px(5.));
        assert!(at(FLIGHT).is_none());
    }
    #[::core::prelude::v1::test]
    fn without_a_trash_it_stays_in_place() {
        let half = pose(icon(), None, SHRINK / 2.).unwrap();
        assert_eq!(half.at.center(), icon().center());
        assert!(half.at.size.width < px(16.) && half.opacity < 1.);
    }
    fn spot(y: f32) -> Spot {
        Spot {
            at: Bounds::new(point(px(0.), px(y)), size(px(16.), px(16.))),
            still: Still::Picture(platform::Picture::blank(4), false),
        }
    }
    #[::core::prelude::v1::test]
    fn a_row_fades_without_anything_flying() {
        let mut vanish = Vanish::default();
        let gone = PathBuf::from("/a/gone");
        let spots = Spots::from_iter([(gone.clone(), spot(0.))]);
        vanish.leave(spots, true, false, Duration::from_secs(9));
        assert!(vanish.ghosts.is_empty() && vanish.opacity_of(&gone).is_some());
        assert!(vanish.opacity_of(Path::new("/a/stays")).is_none());
        let at = |part: f32| faded(Duration::from_secs_f32(FADE * part / 1000.));
        assert!(at(0.) == 1. && (at(0.5) - 0.5).abs() < 0.01 && at(1.5) == 0.);
    }
    #[::core::prelude::v1::test]
    fn what_comes_fades_in_from_when_it_is_first_drawn() {
        let mut vanish = Vanish::default();
        let new = PathBuf::from("/b/new");
        // It left from here a moment ago, and is back.
        vanish.depart([new.clone()], Duration::from_secs(9));
        assert!(vanish.opacity_of(&new).unwrap() > 0.5);
        vanish.come([new.clone()]);
        assert!(vanish.coming[&new].began.get().is_none());
        assert!(vanish.opacity_of(&new).unwrap() < 0.5);
        assert!(vanish.coming[&new].began.get().is_some());
        assert!(vanish.opacity_of(Path::new("/b/old")).is_none());
        vanish.begin();
        assert!(vanish.coming.contains_key(&new));
        let long_ago = Instant::now().checked_sub(Duration::from_secs(2));
        vanish.coming[&new].began.set(long_ago);
        vanish.begin();
        assert!(vanish.opacity_of(&new).is_none());
    }
    #[::core::prelude::v1::test]
    fn a_folder_glows_only_for_a_moment() {
        let mut vanish = Vanish::default();
        let dir = PathBuf::from("/b");
        vanish.got.insert(dir.clone(), Instant::now());
        assert!(vanish.glow_of(&dir).unwrap() > 0.5);
        let long_ago = Instant::now().checked_sub(Duration::from_secs(2));
        vanish.got.insert(dir.clone(), long_ago.unwrap());
        vanish.begin();
        assert!(vanish.glow_of(&dir).is_none());
    }
    #[::core::prelude::v1::test]
    fn many_leave_together_and_none_twice() {
        let mut vanish = Vanish::default();
        let spots = (0..100).map(|n| (PathBuf::from(format!("/a/{n}")), spot(n as f32)));
        vanish.leave(spots.collect(), true, true, Duration::from_secs(9));
        assert_eq!(vanish.ghosts.len(), MOST);
        assert_eq!(vanish.ghosts[0].spot.at.top(), px(0.));
        assert!(vanish.ghosts.iter().all(|g| g.wait <= APART));
        assert_eq!(vanish.opacity_of(Path::new("/a/99")), Some(0.));
        assert!(vanish.opacity_of(Path::new("/b")).is_none());
        vanish.show_all();
        assert!(vanish.opacity_of(Path::new("/a/99")).is_none());
    }
}
