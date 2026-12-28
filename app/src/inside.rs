//! What the commands do in an archive: nothing is written there, and what is
//! in it comes out before anyone else can have it.
use super::*;
use archive::{Leash, bring_out, covers, is_inside};
use jobs::Then;
use locale::trf;
use operations::Work;

/// More than this isn't copied only to have a look at it.
const LOOK: u64 = 1 << 30;
/// Until then nobody wonders what is happening.
const MOMENT: std::time::Duration = std::time::Duration::from_millis(400);

/// Files on their way out, for an app or for Quick Look.
#[derive(Default)]
pub struct Leaving {
    turn: u64,
    /// Letting go of it stops them.
    leash: Option<Leash>,
    /// Quick Look waits for them, and is not open yet.
    pub looked_at: bool,
}
/// What Extract is about.
enum Packed {
    /// Whole archives.
    All(Vec<PathBuf>),
    /// Some of what is in one.
    Some(Vec<PathBuf>),
}
impl Pane {
    /// Whether any of what is selected is in an archive.
    fn has_packed(&self) -> bool {
        self.selected.iter().any(|p| is_inside(p))
    }
}
impl Browser {
    /// Whether this command would write to an archive, or needs files that are
    /// only in one. The same names as in the menus.
    pub fn is_sealed(&self, cmd: &str) -> bool {
        let p = self.pane();
        let beside = || self.panes.get(1 - self.active).map(Pane::path);
        match cmd {
            "Paste" | "Move Item Here" => covers(&self.target(self.active)),
            "New Folder" | "New File" | "Place Shelf Here" | "Copy Shelf Here"
            | "Move Shelf Here" => covers(p.path()),
            "Copy to Other Pane" | "Send to Other Pane" => beside().is_some_and(covers),
            "Move to Other Pane" => p.has_packed() || beside().is_some_and(covers),
            "Rename"
            | "Duplicate"
            | "Compress"
            | "Move to Trash"
            | "Delete Immediately…"
            | "Delete Immediately"
            | "Cut"
            | "Tags"
            | "Share"
            | "Add to Shelf"
            | "Add to Sidebar" => p.has_packed(),
            "Open in Terminal" => covers(p.path()) || p.has_packed(),
            cmd => platform::tags::NAMES.contains(&cmd) && p.has_packed(),
        }
    }
    /// Whether the button to paste belongs under this pane.
    pub fn can_paste(&self, i: usize) -> bool {
        !covers(&self.target(i))
    }
    /// Says why nothing happened. True if that is the case.
    pub fn refuse(&mut self, cmd: &str, cx: &mut Cx) -> bool {
        let sealed = self.is_sealed(cmd);
        if sealed {
            let why = match cmd {
                "Share" | "Add to Shelf" | "Add to Sidebar" | "Open in Terminal" => {
                    tr("Extract it first: it is in an archive")
                }
                _ => tr("Archives can only be read here"),
            };
            self.announce(why, "lock", cx)
        }
        sealed
    }
    fn packed(&self) -> Option<Packed> {
        let p = self.pane();
        if p.selected.is_empty() {
            let archive = archive::outermost(p.path())?;
            return Some(Packed::All(vec![archive]));
        }
        if p.selected.iter().all(|p| is_inside(p)) {
            return Some(Packed::Some(p.paths()));
        }
        let all: Vec<_> = p.chosen().collect();
        let archives = all
            .iter()
            .all(|e| archive::is_archive(e) && !is_inside(&e.path));
        archives.then(|| Packed::All(all.iter().map(|e| e.path.clone()).collect()))
    }
    /// Called while drawing, so it stops at the first that is no archive.
    pub fn can_extract(&self) -> bool {
        let p = self.pane();
        if p.selected.is_empty() {
            return covers(p.path());
        }
        let is = |path: &PathBuf| is_inside(path) || archive::is_file(path);
        p.selected.iter().all(is)
    }
    /// The folder Extract Here is about: the one the archive is in.
    fn beside_archive(&self) -> Option<PathBuf> {
        let one = self.pane().selected.iter().next();
        let archive = match one {
            Some(one) => archive::outermost(one).unwrap_or_else(|| one.clone()),
            None => archive::outermost(self.pane().path())?,
        };
        archive.parent().map(Path::to_owned)
    }
    /// What the menus of files call it. Inside an archive "here" is no place.
    pub fn extract_title(&self) -> String {
        match self.beside_archive() {
            Some(dir) if covers(self.pane().path()) => {
                trf("Extract to “%@”", &[&paths::shown(&dir)])
            }
            _ => tr("Extract Here"),
        }
    }
    pub fn extract_here(&mut self, cx: &mut Cx) {
        if let Some(dir) = self.beside_archive() {
            self.extract(dir, cx)
        }
    }
    pub fn extract_to(&mut self, w: &Window, cx: &mut Cx) {
        if !self.can_extract() {
            return;
        }
        let what = self.packed();
        self.choose_folders(false, w, cx, move |app, dirs, cx| {
            if let (Some(what), Some(dir)) = (what, dirs.into_iter().next()) {
                app.extract_all(what, dir, cx)
            }
        })
    }
    pub fn extract(&mut self, dir: PathBuf, cx: &mut Cx) {
        if let Some(what) = self.packed() {
            self.extract_all(what, dir, cx)
        }
    }
    fn extract_all(&mut self, what: Packed, dir: PathBuf, cx: &mut Cx) {
        match what {
            Packed::Some(paths) => self.transfer(paths, dir, false, Then::default(), cx),
            Packed::All(files) => {
                if covers(&dir) {
                    self.refuse("Paste", cx);
                    return;
                }
                let then = Then {
                    place: Some(dir.clone()),
                    ..Default::default()
                };
                self.perform(Work::Extract(files, dir), then, cx)
            }
        }
    }
    /// Take files out for `then`, which gets those that came out. What it had
    /// asked for before is given up.
    pub fn take_out(
        &mut self,
        files: Vec<PathBuf>,
        most: u64,
        cx: &mut Cx,
        then: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Cx) + 'static,
    ) {
        let leash = Leash::default();
        let stop = leash.stop();
        self.leaving.turn += 1;
        self.leaving.leash = Some(leash);
        self.leaving.looked_at = false;
        let turn = self.leaving.turn;
        let first = files.first().map(|p| name(p)).unwrap_or_default();
        let task = cx
            .background_executor()
            .spawn(async move { bring_out(files, most, &stop) });
        cx.spawn(async move |this, cx| {
            let wait = cx.spawn({
                let this = this.clone();
                async move |cx| {
                    cx.background_executor().timer(MOMENT).await;
                    this.update(cx, |app, cx| {
                        let text = trf("Taking “%@” out of the archive…", &[&first]);
                        app.announce(text, "archivebox", cx)
                    })
                    .ok();
                }
            });
            let (files, failed) = task.await;
            drop(wait);
            this.update(cx, |app, cx| {
                if app.leaving.turn != turn {
                    return;
                }
                app.leaving.leash = None;
                app.leaving.looked_at = false;
                if !failed.is_empty() {
                    let (title, detail) = operations::unopened(&failed);
                    app.fail(title, detail)
                }
                if !files.is_empty() {
                    then(app, files, cx)
                }
                cx.notify()
            })
            .ok();
        })
        .detach()
    }
    /// Quick Look, which needs files that are really there.
    pub fn look_at(&mut self, files: Vec<PathBuf>, cx: &mut Cx) {
        if !files.iter().any(|p| is_inside(p)) {
            self.leaving = Leaving {
                turn: self.leaving.turn + 1,
                ..Default::default()
            };
            return platform::preview(files);
        }
        self.take_out(files, LOOK, cx, |_, files, _| platform::preview(files));
        self.leaving.looked_at = true
    }
    pub fn stop_looking(&mut self) {
        if self.leaving.looked_at {
            self.leaving = Leaving {
                turn: self.leaving.turn + 1,
                ..Default::default()
            }
        }
    }
}
