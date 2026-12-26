use super::*;
use view::*;
#[derive(Clone)]
pub struct Drag(pub Arc<Vec<(PathBuf, bool)>>);
impl Drag {
    pub fn paths(&self) -> Vec<PathBuf> {
        self.0.iter().map(|(p, _)| p.clone()).collect()
    }
}
impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .rounded_lg()
            .p_2()
            .bg(rgb(ACCENT))
            .text_color(rgb(0xffffff))
            .child(if self.0.len() == 1 {
                name(&self.0[0].0)
            } else {
                format!("{} items", self.0.len())
            })
    }
}
pub fn source(cell: Stateful<Div>, drag: Drag) -> Stateful<Div> {
    cell.on_drag(drag, |files, _, _, cx| cx.new(|_| files.clone()))
        .external_drag_payload(|drag: &Drag, _, _| {
            Some(ExternalDragPayload::Files(FileDragPaths::new(
                drag.0.iter().cloned(),
            )))
        })
}
pub fn target(cell: Stateful<Div>, path: PathBuf, cx: &mut Cx) -> Stateful<Div> {
    let destination = path.clone();
    cell.drag_over::<Drag>(|s, _, _, _| s.bg(rgb(ACCENT)))
        .drag_over::<ExternalPaths>(|s, _, _, _| s.bg(rgb(ACCENT)))
        .on_drop(cx.listener(move |_app, d: &Drag, w, cx| {
            cx.stop_propagation();
            let files = d.paths();
            let path = destination.clone();
            let copy = w.modifiers().alt;
            let task = cx.background_executor().spawn(async move {
                let device = |p: &Path| {
                    p.symlink_metadata()
                        .ok()
                        .map(|m| found_core::sys::file_id(&m).0)
                };
                let dest = device(&path);
                let moving = !copy && dest.is_some() && files.iter().all(|p| device(p) == dest);
                (files, path, moving)
            });
            cx.spawn(async move |this, cx| {
                let (files, path, moving) = task.await;
                this.update(cx, |app, cx| app.transfer(files, path, moving, cx))
                    .ok();
            })
            .detach()
        }))
        .on_drop(cx.listener(move |app, d: &ExternalPaths, _, cx| {
            cx.stop_propagation();
            app.transfer(d.0.to_vec(), path.clone(), false, cx)
        }))
}
