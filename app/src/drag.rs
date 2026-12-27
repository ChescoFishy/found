//! Ordinary drags move on one disk and copy across disks. Shelf drags follow
//! the transfer preference. Option always requests a copy outside the Trash.
use super::*;
use theme::look;

#[derive(Clone, Default)]
pub struct Drag {
    pub files: Arc<Vec<(PathBuf, bool)>>,
    from_shelf: bool,
}
impl Drag {
    pub fn new(files: Vec<(PathBuf, bool)>) -> Self {
        Self {
            files: Arc::new(files),
            from_shelf: false,
        }
    }
    pub fn shelf(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self {
            files: Arc::new(paths.into_iter().map(|p| (p, false)).collect()),
            from_shelf: true,
        }
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        self.files.iter().map(|(p, _)| p.clone()).collect()
    }
}
impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = look();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .rounded_full()
            .px(px(12.))
            .py(px(5.))
            .max_w(px(260.))
            .bg(t.accent)
            .text_size(px(12.))
            .text_color(view::on_accent(&t))
            .child(match &self.files[..] {
                [(one, _)] => div().truncate().child(name(one)),
                all => div().child(locale::count(all.len())),
            })
    }
}
pub fn source(cell: Stateful<Div>, drag: Drag) -> Stateful<Div> {
    cell.on_drag(drag, |files, _, _, cx| cx.new(|_| files.clone()))
        .external_drag_payload(|drag: &Drag, _, _| {
            Some(ExternalDragPayload::Files(FileDragPaths::new(
                drag.files.iter().cloned(),
            )))
        })
}
/// Whether anything would happen. A folder can't go into itself, and what is
/// here already stays, unless a copy of it is wanted.
fn fits<'a>(mut files: impl Iterator<Item = &'a Path>, into: &Path, copy: bool) -> bool {
    let mut some = false;
    files.all(|p| {
        some |= copy || p.parent() != Some(into);
        !into.starts_with(p)
    }) && some
}
fn wash() -> Rgba {
    let t = look();
    Rgba {
        a: 0.28,
        ..t.accent
    }
}
pub fn target(cell: Stateful<Div>, path: PathBuf, cx: &mut Cx) -> Stateful<Div> {
    let [inner, outer, drop] = [path.clone(), path.clone(), path.clone()];
    let show = |style: StyleRefinement, fits: bool| {
        if fits { style.bg(wash()) } else { style }
    };
    let shelf_copy = cx.global::<Settings>().shelf_action != settings::ShelfAction::Move;
    cell.drag_over::<Drag>(move |s, d, w, _| {
        let files = d.files.iter().map(|(p, _)| p.as_path());
        show(
            s,
            fits(
                files,
                &inner,
                w.modifiers().alt || (d.from_shelf && shelf_copy),
            ),
        )
    })
    .drag_over::<ExternalPaths>(move |s, d, w, _| {
        let files = d.0.iter().map(PathBuf::as_path);
        show(s, fits(files, &outer, w.modifiers().alt))
    })
    .on_drop(cx.listener(move |app, d: &Drag, w, cx| {
        cx.stop_propagation();
        if d.from_shelf && drop != customize::trash() {
            let action = if w.modifiers().alt {
                settings::ShelfAction::Copy
            } else {
                app.settings.shelf_action
            };
            if fits(
                d.files.iter().map(|(p, _)| p.as_path()),
                &drop,
                action != settings::ShelfAction::Move,
            ) {
                app.place_shelf(d.paths(), drop.clone(), action, w, cx);
            }
        } else {
            app.receive(d.paths(), drop.clone(), w, cx)
        }
    }))
    .on_drop(cx.listener(move |app, d: &ExternalPaths, w, cx| {
        cx.stop_propagation();
        app.receive(d.0.to_vec(), path.clone(), w, cx)
    }))
}
impl Browser {
    pub fn receive(&mut self, files: Vec<PathBuf>, into: PathBuf, w: &Window, cx: &mut Cx) {
        let bin = into == customize::trash();
        let copy = w.modifiers().alt && !bin;
        if !fits(files.iter().map(PathBuf::as_path), &into, copy) {
            return;
        }
        if bin {
            // Wherever the Trash is shown. macOS notes there where things
            // came from, and other disks have one of their own.
            let work = operations::Work::Trash(operations::outermost(files));
            return self.perform(work, Default::default(), cx);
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
            this.update(cx, |app, cx| {
                app.transfer(files, into, moving, Default::default(), cx)
            })
            .ok();
        })
        .detach()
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
