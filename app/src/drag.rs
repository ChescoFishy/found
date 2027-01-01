//! Ordinary drags move on one disk and copy across disks. Shelf drags follow
//! the transfer preference. Option always requests a copy outside the Trash.
use super::*;
use platform::file_drag::{self, DropOp, IncomingDrag};
use std::{cell::RefCell, ffi::OsStr, path::Component};
use theme::look;

#[derive(Clone, Default)]
pub struct Drag {
    pub files: Arc<Vec<(PathBuf, bool)>>,
    from_shelf: bool,
    leader: Option<PathBuf>,
}
impl Drag {
    pub fn new(files: Vec<(PathBuf, bool)>) -> Self {
        Self {
            files: Arc::new(files),
            from_shelf: false,
            leader: None,
        }
    }
    pub fn shelf(files: impl IntoIterator<Item = (PathBuf, bool)>) -> Self {
        Self {
            files: Arc::new(files.into_iter().collect()),
            from_shelf: true,
            leader: None,
        }
    }
    pub fn with_leader(mut self, path: PathBuf) -> Self {
        self.leader = Some(path);
        self
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        self.files.iter().map(|(p, _)| p.clone()).collect()
    }
    pub fn has_dir(&self) -> bool {
        self.files.iter().any(|(_, dir)| *dir)
    }
}

/// Renders nothing while AppKit draws the native drag preview; falls back to
/// a GPUI badge only when a native session couldn't start (such as headless tests).
struct DragPreview(Option<Drag>);
impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let Some(drag) = &self.0 else {
            return Empty.into_any_element();
        };
        let t = look();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_full()
            .px(px(12.))
            .py(px(5.))
            .max_w(px(260.))
            .bg(t.accent_fill)
            .text_size(px(12.))
            .text_color(t.on_accent)
            .child(match &drag.files[..] {
                [(one, _)] => div().truncate().child(name(one)),
                all => div().child(locale::count(all.len())),
            })
            .into_any_element()
    }
}

pub fn source(cell: Stateful<Div>, drag: Drag) -> Stateful<Div> {
    cell.on_drag(drag, |drag, _, window, cx| {
        let shelf_action = cx.global::<Settings>().shelf_action;
        if let Some(started) = file_drag::start(
            window,
            drag.files.clone(),
            drag.from_shelf,
            shelf_action,
            drag.leader.as_deref(),
        ) {
            clear_device_cache();
            let handle = window.window_handle();
            let from_shelf = drag.from_shelf;
            cx.spawn(async move |cx| {
                let ended = started.ended.recv().await.ok();
                cx.update(|cx| {
                    if file_drag::current_generation() == 0 {
                        clear_device_cache();
                        let _ = handle.update(cx, |_, window, cx| {
                            cx.stop_active_drag(window);
                        });
                        menubar_panel::drag_ended(cx);
                    }
                    if from_shelf && ended.is_some_and(|e| e.moved_or_deleted) {
                        session::prune_shelf_app(cx);
                    }
                });
            })
            .detach();
            cx.new(|_| DragPreview(None))
        } else {
            cx.new(|_| DragPreview(Some(drag.clone())))
        }
    })
}

/// Whether Option is held right now, checking live macOS modifier flags so
/// pressing or releasing Option mid-drag updates both highlight and transfer.
pub fn copy_requested(w: &Window) -> bool {
    w.modifiers().alt || file_drag::option_down()
}

/// Whether an `ExternalPaths` drag may contain a directory (using exact metadata
/// when the drag originated in Found, and assuming true for unknown external apps).
pub fn external_may_have_dir(_: &ExternalPaths) -> bool {
    match file_drag::active_drag_for_external() {
        Some((files, _)) => files.iter().any(|(_, dir)| *dir),
        None => true,
    }
}

/// Whether the active native drag hovering a pin target contains (or may contain)
/// a directory.
pub fn incoming_may_have_dir() -> Option<bool> {
    match file_drag::incoming_drag()? {
        IncomingDrag::Known { files, .. } => Some(files.iter().any(|(_, dir)| *dir)),
        IncomingDrag::External(paths) => Some(!paths.is_empty()),
    }
}

/// Non-blocking device-id cache for live Move vs Copy cursor badges during drag.
const MAX_DEV_CACHE: usize = 256;
const MAX_SOURCE_STATS: usize = 32;

thread_local! {
    static TARGET_DEVS: RefCell<HashMap<PathBuf, Option<u64>>> = RefCell::default();
    static TARGET_PENDING: RefCell<HashSet<PathBuf>> = RefCell::default();
    static SOURCE_DEVS: RefCell<HashMap<PathBuf, Option<u64>>> = RefCell::default();
    static SOURCE_PENDING: RefCell<HashSet<PathBuf>> = RefCell::default();
}

fn clear_device_cache() {
    TARGET_DEVS.with_borrow_mut(HashMap::clear);
    TARGET_PENDING.with_borrow_mut(HashSet::clear);
    SOURCE_DEVS.with_borrow_mut(HashMap::clear);
    SOURCE_PENDING.with_borrow_mut(HashSet::clear);
}

fn volume_prefix(path: &Path) -> Option<&OsStr> {
    let mut parts = path.components();
    if !matches!(parts.next(), Some(Component::RootDir)) {
        return None;
    }
    match parts.next() {
        Some(Component::Normal(top)) if top == OsStr::new("Volumes") => match parts.next() {
            Some(Component::Normal(vol)) => Some(vol),
            _ => None,
        },
        _ => None,
    }
}

fn same_volume_guess(src: &Path, dst: &Path) -> bool {
    volume_prefix(src) == volume_prefix(dst)
}

fn cached_target_dev(into: &Path, cx: &App) -> Option<Option<u64>> {
    if let Some(dev) = TARGET_DEVS.with_borrow(|m| m.get(into).copied()) {
        return Some(dev);
    }
    let can_spawn = TARGET_DEVS.with_borrow(|m| m.len() < MAX_DEV_CACHE)
        && TARGET_PENDING.with_borrow_mut(|p| p.insert(into.to_path_buf()));
    if can_spawn {
        let path = into.to_path_buf();
        let task = cx.background_executor().spawn(async move {
            let dev = path.metadata().ok().map(|m| found_core::sys::file_id(&m).0);
            (path, dev)
        });
        cx.spawn(async move |cx| {
            let (path, dev) = task.await;
            cx.update(|_| {
                TARGET_PENDING.with_borrow_mut(|p| p.remove(&path));
                TARGET_DEVS.with_borrow_mut(|m| {
                    if m.len() < MAX_DEV_CACHE {
                        m.insert(path, dev);
                    }
                });
            });
        })
        .detach();
    }
    None
}

fn cached_source_dev(path: &Path, cx: &App) -> Option<Option<u64>> {
    if let Some(dev) = SOURCE_DEVS.with_borrow(|m| m.get(path).copied()) {
        return Some(dev);
    }
    let can_spawn = SOURCE_DEVS.with_borrow(|m| m.len() < MAX_DEV_CACHE)
        && SOURCE_PENDING.with_borrow_mut(|p| p.insert(path.to_path_buf()));
    if can_spawn {
        let probe = path.to_path_buf();
        let task = cx.background_executor().spawn(async move {
            let dev = probe
                .symlink_metadata()
                .ok()
                .map(|m| found_core::sys::file_id(&m).0);
            (probe, dev)
        });
        cx.spawn(async move |cx| {
            let (probe, dev) = task.await;
            cx.update(|_| {
                SOURCE_PENDING.with_borrow_mut(|p| p.remove(&probe));
                SOURCE_DEVS.with_borrow_mut(|m| {
                    if m.len() < MAX_DEV_CACHE {
                        m.insert(probe, dev);
                    }
                });
            });
        })
        .detach();
    }
    None
}

fn same_disk_hint(files: &[&Path], into: &Path, cx: &App) -> bool {
    let target = cached_target_dev(into, cx);
    let mut probes: Vec<&Path> = Vec::new();
    if files.len() <= MAX_SOURCE_STATS {
        probes.extend_from_slice(files);
    } else {
        for &file in files {
            let key =
                if volume_prefix(file).is_some() && file.parent() == Some(Path::new("/Volumes")) {
                    file
                } else {
                    file.parent().unwrap_or(file)
                };
            if !probes.contains(&key) {
                probes.push(key);
                if probes.len() >= MAX_SOURCE_STATS {
                    break;
                }
            }
        }
    }
    let mut all_known = target.is_some();
    let mut all_same = target.flatten().is_some();
    for probe in probes {
        match cached_source_dev(probe, cx) {
            Some(dev) => {
                if let Some(target_dev) = target {
                    all_same &= dev == target_dev;
                }
            }
            None => all_known = false,
        }
    }
    if all_known {
        all_same
    } else {
        files.iter().all(|p| same_volume_guess(p, into))
    }
}

/// Whether anything would happen. A folder can't go into itself, and what is
/// here already stays, unless a copy of it is wanted.
fn fits<'a>(mut files: impl Iterator<Item = &'a Path>, into: &Path, copy: bool) -> bool {
    if archive::covers(into) {
        return false;
    }
    let bin = into.ends_with(".Trash");
    let mut some = false;
    files.all(|p| {
        some |= copy || p.parent() != Some(into);
        !into.starts_with(p) && !(bin && archive::is_inside(p))
    }) && some
}

fn target_drop_op(
    files: &[&Path],
    into: &Path,
    trash: &Path,
    from_shelf: bool,
    shelf_action: settings::ShelfAction,
    copy_key: bool,
    same_disk: bool,
) -> DropOp {
    if into == trash {
        return if fits(files.iter().copied(), into, false) {
            DropOp::Move
        } else {
            DropOp::None
        };
    }
    if from_shelf {
        let action = if copy_key {
            settings::ShelfAction::Copy
        } else {
            shelf_action
        };
        if !fits(
            files.iter().copied(),
            into,
            action != settings::ShelfAction::Move,
        ) {
            return DropOp::None;
        }
        return match action {
            settings::ShelfAction::Copy => DropOp::Copy,
            settings::ShelfAction::Move => DropOp::Move,
            settings::ShelfAction::Ask => DropOp::Generic,
        };
    }
    if !fits(files.iter().copied(), into, copy_key) {
        return DropOp::None;
    }
    if copy_key || !same_disk || files.iter().any(|p| archive::is_inside(p)) {
        DropOp::Copy
    } else {
        DropOp::Move
    }
}

fn wash() -> Rgba {
    let t = look();
    Rgba {
        a: 0.28,
        ..t.accent
    }
}

/// What a target looked like under the files, on its way out: they are in.
pub fn glow(part: f32) -> Div {
    let wash = wash();
    let wash = Rgba {
        a: wash.a * part,
        ..wash
    };
    div().absolute().inset_0().bg(wash)
}

pub fn target(cell: Stateful<Div>, path: PathBuf, cx: &mut Cx) -> Stateful<Div> {
    let [inner, outer, hover, drop] = [path.clone(), path.clone(), path.clone(), path.clone()];
    let show = |style: StyleRefinement, fits: bool| {
        if fits { style.bg(wash()) } else { style }
    };
    let shelf_action = cx.global::<Settings>().shelf_action;
    let shelf_copy = shelf_action != settings::ShelfAction::Move;
    let trash = customize::trash();
    let [trash_inner, trash_outer, trash_hover] = [trash.clone(), trash.clone(), trash];
    cell.drag_over::<Drag>(move |s, d, w, _| {
        let files = d.files.iter().map(|(p, _)| p.as_path());
        let copy = inner != trash_inner && (copy_requested(w) || (d.from_shelf && shelf_copy));
        show(s, fits(files, &inner, copy))
    })
    .drag_over::<ExternalPaths>(move |s, d, w, _| {
        let from_shelf = file_drag::active_drag_for_external().is_some_and(|(_, shelf)| shelf);
        let files = d.0.iter().map(PathBuf::as_path);
        let copy = outer != trash_outer && (copy_requested(w) || (from_shelf && shelf_copy));
        show(s, fits(files, &outer, copy))
    })
    .on_mouse_move(move |_, w, cx| {
        if !file_drag::is_hovering_native_drag() {
            return;
        }
        let Some(incoming) = file_drag::incoming_drag() else {
            return;
        };
        let copy_key = copy_requested(w);
        let op = match &incoming {
            IncomingDrag::Known { files, from_shelf } => {
                let refs: Vec<&Path> = files.iter().map(|(p, _)| p.as_path()).collect();
                let same_disk = if *from_shelf || copy_key || hover == trash_hover {
                    true
                } else {
                    same_disk_hint(&refs, &hover, cx)
                };
                target_drop_op(
                    &refs,
                    &hover,
                    &trash_hover,
                    *from_shelf,
                    shelf_action,
                    copy_key,
                    same_disk,
                )
            }
            IncomingDrag::External(paths) => {
                let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
                let same_disk = if copy_key || hover == trash_hover {
                    true
                } else {
                    same_disk_hint(&refs, &hover, cx)
                };
                target_drop_op(
                    &refs,
                    &hover,
                    &trash_hover,
                    false,
                    shelf_action,
                    copy_key,
                    same_disk,
                )
            }
        };
        file_drag::claim_drop_op(op);
    })
    .on_drop(cx.listener(move |app, d: &Drag, w, cx| {
        cx.stop_propagation();
        if d.from_shelf && drop != customize::trash() {
            let action = if copy_requested(w) {
                settings::ShelfAction::Copy
            } else {
                app.settings.shelf_action
            };
            if fits(
                d.files.iter().map(|(p, _)| p.as_path()),
                &drop,
                action != settings::ShelfAction::Move,
            ) {
                file_drag::accept_drop();
                app.place_shelf(d.paths(), drop.clone(), action, w, cx);
            }
        } else {
            let then = jobs::Then {
                shelf: d.from_shelf,
                ..Default::default()
            };
            if app.receive_with(d.paths(), drop.clone(), copy_requested(w), then, cx) {
                file_drag::accept_drop();
            }
        }
    }))
    .on_drop(cx.listener(move |app, d: &ExternalPaths, w, cx| {
        cx.stop_propagation();
        let copy = copy_requested(w);
        let Some((known, from_shelf)) = file_drag::active_drag_for_external() else {
            if fits(
                d.0.iter().map(PathBuf::as_path),
                &path,
                copy && path != customize::trash(),
            ) {
                file_drag::accept_drop();
                let into = path.clone();
                platform::with_stored(d.0.to_vec(), app, cx, move |app, files, cx| {
                    // Check again with the names as the disk has them.
                    app.receive(files, into, copy, cx);
                });
            }
            return;
        };
        let files: Vec<_> = known.iter().map(|(path, _)| path.clone()).collect();
        if from_shelf && path != customize::trash() {
            let action = if copy_requested(w) {
                settings::ShelfAction::Copy
            } else {
                app.settings.shelf_action
            };
            if fits(
                files.iter().map(PathBuf::as_path),
                &path,
                action != settings::ShelfAction::Move,
            ) {
                file_drag::accept_drop();
                app.place_shelf(files, path.clone(), action, w, cx);
            }
        } else {
            let then = jobs::Then {
                shelf: from_shelf,
                ..Default::default()
            };
            if app.receive_with(files, path.clone(), copy, then, cx) {
                file_drag::accept_drop();
            }
        }
    }))
}

impl Browser {
    fn receive(&mut self, files: Vec<PathBuf>, into: PathBuf, copy: bool, cx: &mut Cx) -> bool {
        self.receive_with(files, into, copy, Default::default(), cx)
    }
    fn receive_with(
        &mut self,
        files: Vec<PathBuf>,
        into: PathBuf,
        copy: bool,
        then: jobs::Then,
        cx: &mut Cx,
    ) -> bool {
        let bin = into == customize::trash();
        let copy = copy && !bin;
        if !fits(files.iter().map(PathBuf::as_path), &into, copy) {
            return false;
        }
        if bin {
            // Wherever the Trash is shown. macOS notes there where things
            // came from, and other disks have one of their own.
            let work = operations::Work::Trash(operations::outermost(files));
            self.perform(work, then, cx);
            return true;
        }
        let task = cx.background_executor().spawn(async move {
            let device = |m: std::fs::Metadata| found_core::sys::file_id(&m).0;
            // A link is moved itself, but what is dropped on one lands
            // where it leads.
            let disk = into.metadata().ok().map(device);
            let same = |p: &PathBuf| p.symlink_metadata().ok().map(device) == disk;
            let moving = !copy && disk.is_some() && files.iter().all(same);
            (files, into, moving)
        });
        cx.spawn(async move |this, cx| {
            let (files, into, moving) = task.await;
            this.update(cx, |app, cx| app.transfer(files, into, moving, then, cx))
                .ok();
        })
        .detach();
        true
    }
}

#[::core::prelude::v1::test]
fn drops_that_would_do_nothing_or_harm_are_refused() {
    let into =
        |files: &[&str], to: &str, copy| fits(files.iter().map(Path::new), Path::new(to), copy);
    assert!(into(&["/a/x", "/b/y"], "/a", false));
    assert!(!into(&["/a/x"], "/a", false));
    assert!(into(&["/a/x"], "/a", true));
    assert!(!into(&["/a"], "/a/b", true));
    assert!(!into(&["/a"], "/a", true));
    assert!(into(&["/a"], "/ab", false));
    assert!(!into(&[], "/a", true));
}

#[::core::prelude::v1::test]
fn volume_guess_distinguishes_mounted_volumes() {
    assert!(same_volume_guess(
        Path::new("/Users/me/Desktop/a.txt"),
        Path::new("/Users/me/Documents")
    ));
    assert!(!same_volume_guess(
        Path::new("/Users/me/Desktop/a.txt"),
        Path::new("/Volumes/Backup/Folder")
    ));
    assert!(same_volume_guess(
        Path::new("/Volumes/Backup/a.txt"),
        Path::new("/Volumes/Backup/Sub")
    ));
    assert!(!same_volume_guess(
        Path::new("/Volumes/DiskA/a.txt"),
        Path::new("/Volumes/DiskB/Sub")
    ));
}

#[::core::prelude::v1::test]
fn target_drop_op_matches_file_and_shelf_transfer_semantics() {
    use settings::ShelfAction;
    let trash = Path::new("/Users/me/.Trash");
    let src = [Path::new("/Users/me/Desktop/a.txt")];
    let same_dir = Path::new("/Users/me/Desktop");
    let other_dir = Path::new("/Users/me/Documents");

    // Regular drag: Move on same disk, Copy across disks or with Option, refused in same folder without Option.
    assert_eq!(
        target_drop_op(&src, same_dir, trash, false, ShelfAction::Ask, false, true),
        DropOp::None
    );
    assert_eq!(
        target_drop_op(&src, same_dir, trash, false, ShelfAction::Ask, true, true),
        DropOp::Copy
    );
    assert_eq!(
        target_drop_op(&src, other_dir, trash, false, ShelfAction::Ask, false, true),
        DropOp::Move
    );
    assert_eq!(
        target_drop_op(
            &src,
            other_dir,
            trash,
            false,
            ShelfAction::Ask,
            false,
            false
        ),
        DropOp::Copy
    );
    assert_eq!(
        target_drop_op(&src, other_dir, trash, false, ShelfAction::Ask, true, true),
        DropOp::Copy
    );

    // Trash always moves (even with Option or from shelf) and refuses files already in Trash.
    assert_eq!(
        target_drop_op(&src, trash, trash, false, ShelfAction::Copy, true, false),
        DropOp::Move
    );
    assert_eq!(
        target_drop_op(&src, trash, trash, true, ShelfAction::Copy, false, true),
        DropOp::Move
    );
    let in_trash = [Path::new("/Users/me/.Trash/old.txt")];
    assert_eq!(
        target_drop_op(&in_trash, trash, trash, false, ShelfAction::Ask, true, true),
        DropOp::None
    );

    // Shelf drag respects ShelfAction and Option override.
    assert_eq!(
        target_drop_op(&src, same_dir, trash, true, ShelfAction::Ask, false, true),
        DropOp::Generic
    );
    assert_eq!(
        target_drop_op(&src, same_dir, trash, true, ShelfAction::Copy, false, true),
        DropOp::Copy
    );
    assert_eq!(
        target_drop_op(&src, same_dir, trash, true, ShelfAction::Move, false, true),
        DropOp::None
    );
    assert_eq!(
        target_drop_op(&src, other_dir, trash, true, ShelfAction::Move, false, true),
        DropOp::Move
    );
    assert_eq!(
        target_drop_op(&src, same_dir, trash, true, ShelfAction::Move, true, true),
        DropOp::Copy
    );

    // Folder into itself is always refused, even from shelf or with Option.
    let folder = [Path::new("/Users/me/Folder")];
    assert_eq!(
        target_drop_op(
            &folder,
            Path::new("/Users/me/Folder/Sub"),
            trash,
            true,
            ShelfAction::Copy,
            true,
            true
        ),
        DropOp::None
    );
}

#[::core::prelude::v1::test]
fn shelf_drag_preserves_directory_flags_and_leader() {
    let dir = PathBuf::from("/tmp/folder");
    let app = PathBuf::from("/Applications/Found.app");
    let file = PathBuf::from("/tmp/note.txt");
    let shelf = Drag::shelf([(file.clone(), false), (dir.clone(), true)]).with_leader(dir.clone());
    assert!(shelf.from_shelf);
    assert!(shelf.has_dir());
    assert_eq!(shelf.leader.as_deref(), Some(dir.as_path()));
    assert_eq!(shelf.paths(), vec![file.clone(), dir]);

    let files_only = Drag::shelf([(file, false)]);
    assert!(!files_only.has_dir());

    let app_drag = Drag::new(vec![(app.clone(), true)]);
    assert!(!app_drag.from_shelf);
    assert!(app_drag.has_dir());
    assert_eq!(app_drag.paths(), vec![app]);
}
