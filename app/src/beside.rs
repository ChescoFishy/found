//! The folders next to the one you are in: an arrow of the path opens a list
//! of what else is inside the folder before it. Typing narrows it down, and
//! the arrow keys walk through it and along the path.
use super::*;
use found_core::name::fold;
use locale::trf;
use theme::look;
use view::{col, row, symbol_in};

pub const PANEL: &str = "Neighboring Folders";
const ROW: f32 = 26.;
const WIDTH: f32 = 250.;

#[derive(Default)]
pub struct Beside {
    pane: usize,
    /// The folder before the arrow, whose folders these are.
    pub inside: PathBuf,
    /// The one of them the path leads through.
    here: PathBuf,
    rows: Vec<PathBuf>,
    read: bool,
    failed: bool,
    typed: String,
    /// Which of them fit what is typed, the best first.
    fits: Vec<usize>,
    cursor: usize,
    scroll: UniformListScrollHandle,
    /// The click that closed it, which does not open it again.
    left: Option<Point<Pixels>>,
    task: Option<Task<()>>,
}
/// Those that begin with it come before those that only contain it.
fn fitting(rows: &[PathBuf], typed: &str) -> Vec<usize> {
    let typed = fold(typed.trim());
    let names = rows.iter().map(|p| fold(&paths::shown(p)));
    let mut all: Vec<_> = names
        .enumerate()
        .filter_map(|(n, name)| Some((name.find(&typed)? > 0, n)))
        .collect();
    all.sort();
    all.into_iter().map(|(_, n)| n).collect()
}
impl Beside {
    fn chosen(&self) -> Option<&PathBuf> {
        self.rows.get(*self.fits.get(self.cursor)?)
    }
    fn look_for(&mut self, typed: String) {
        self.fits = fitting(&self.rows, &typed);
        self.typed = typed;
        let here = self.fits.iter().position(|n| self.rows[*n] == self.here);
        self.cursor = here.filter(|_| self.typed.is_empty()).unwrap_or(0);
        self.scroll
            .scroll_to_item(self.cursor, ScrollStrategy::Center)
    }
}
impl Browser {
    pub fn is_beside(&self, i: usize, inside: &Path) -> bool {
        self.panel == PANEL && self.beside.pane == i && self.beside.inside == inside
    }
    pub fn beside_in(&self, i: usize) -> bool {
        self.beside.pane == i
    }
    /// From a click on the arrow behind `inside`.
    pub fn press_beside(
        &mut self,
        i: usize,
        inside: PathBuf,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let same = self.beside.pane == i && self.beside.inside == inside;
        if self.beside.left.take() == Some(at) && same {
            return;
        }
        self.open_beside(i, inside, w, cx)
    }
    pub fn open_beside(&mut self, i: usize, inside: PathBuf, w: &mut Window, cx: &mut Cx) {
        let steps = bar::way(&self.target(i));
        let Some(at) = steps.iter().position(|p| *p == inside) else {
            return;
        };
        let Some(here) = steps.get(at + 1).cloned() else {
            return;
        };
        self.leave_field(w, cx);
        self.activate(i, cx);
        self.panel = PANEL;
        w.focus(&self.focus, cx);
        let folder = inside.clone();
        let from = here.clone();
        self.beside = Beside {
            pane: i,
            inside,
            here,
            ..Default::default()
        };
        let options = settings::Options::default();
        let hidden = self.settings.hidden_for(self.settings.get(&folder));
        let reading = cx.background_executor().spawn(async move {
            let stop = Default::default();
            let all = archive::list(&folder, hidden, options.order(), &stop)?;
            // Next to an archive on show, others are neighbors as well.
            let packed = archive::is_file(&from) || archive::is_inside(&folder);
            let folders = all
                .into_iter()
                .filter(|e| e.is_folder() || packed && archive::enters(e));
            Ok::<_, std::io::Error>(folders.map(|e| e.path).collect::<Vec<_>>())
        });
        self.beside.task = Some(cx.spawn(async move |this, cx| {
            let rows = reading.await;
            let _ = this.update(cx, |app, cx| {
                let b = &mut app.beside;
                b.read = true;
                b.failed = rows.is_err();
                b.rows = rows.unwrap_or_default();
                let typed = std::mem::take(&mut b.typed);
                b.look_for(typed);
                cx.notify()
            });
        }));
        cx.notify()
    }
    fn pick_beside(&mut self, path: PathBuf, tab: bool, w: &mut Window, cx: &mut Cx) {
        self.dismiss(w, cx);
        self.activate(self.beside.pane, cx);
        if tab {
            self.new_tab(path, cx)
        } else {
            self.go(path, cx)
        }
    }
    pub fn beside_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        let b = &mut self.beside;
        let n = b.fits.len();
        let to = |b: &mut Beside, cursor: usize| {
            b.cursor = cursor;
            b.scroll.scroll_to_item(cursor, ScrollStrategy::Nearest);
        };
        match k.key.as_str() {
            "escape" if !b.typed.is_empty() => b.look_for(String::new()),
            "escape" | "tab" => return self.dismiss(w, cx),
            "enter" => {
                if let Some(path) = b.chosen().cloned() {
                    return self.pick_beside(path, k.modifiers.platform, w, cx);
                }
            }
            "down" if n > 0 => to(b, (b.cursor + 1) % n),
            "up" if n > 0 => to(b, (b.cursor + n - 1) % n),
            "home" | "pageup" if n > 0 => to(b, 0),
            "end" | "pagedown" if n > 0 => to(b, n - 1),
            "left" | "right" => {
                let i = b.pane;
                let steps = bar::way(&self.target(i));
                let at = steps.iter().position(|p| *p == self.beside.inside);
                let next = at.and_then(|at| {
                    if k.key == "left" {
                        at.checked_sub(1)
                    } else {
                        Some(at + 1).filter(|n| n + 1 < steps.len())
                    }
                });
                if let Some(next) = next {
                    return self.open_beside(i, steps[next].clone(), w, cx);
                }
            }
            "backspace" => {
                let mut typed = std::mem::take(&mut b.typed);
                typed.pop();
                b.look_for(typed)
            }
            _ if k.modifiers.platform || k.modifiers.control => {}
            _ => {
                let Some(c) = &k.key_char else { return };
                // Until they are read it only waits.
                let typed = format!("{}{c}", b.typed);
                b.look_for(typed)
            }
        }
        cx.notify()
    }
    /// Hangs on the arrow, towards where there is room.
    pub fn beside_list(&self, above: bool, cx: &mut Cx) -> Option<AnyElement> {
        let b = &self.beside;
        if !b.read {
            return None;
        }
        let t = look();
        let n = b.fits.len();
        let words = if b.failed {
            Some(tr("Found can’t open this folder yet"))
        } else if n == 0 {
            Some(trf(
                "There is no “%1$@” in %2$@",
                &[&b.typed.trim(), &paths::short(&b.inside)],
            ))
        } else {
            (!b.typed.is_empty()).then(|| b.typed.clone())
        };
        let head = words.map(|words| {
            row()
                .h(px(24.))
                .px(px(8.))
                .text_size(px(11.))
                .text_color(t.soft)
                .child(div().truncate().child(words))
        });
        let rows = uniform_list(
            "beside",
            n,
            cx.processor(|app: &mut Self, range: std::ops::Range<usize>, _, cx| {
                range.map(|n| app.beside_row(n, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&b.scroll)
        .h(px(ROW * n.min(12) as f32));
        let list = col()
            .id("beside-list")
            .role(Role::ListBox)
            .aria_label(trf("Folders in “%@”", &[&paths::shown(&b.inside)]))
            .occlude()
            .w(px(WIDTH))
            .p(px(4.))
            .rounded(theme::round(10.))
            .bg(t.panel)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .text_size(px(12.))
            .font_weight(FontWeight::NORMAL)
            .children(head)
            .child(rows)
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|app, e: &MouseDownEvent, w, cx| {
                app.beside.left = Some(e.position);
                app.dismiss(w, cx)
            }));
        let from = point(0., if above { 4. } else { -4. });
        let key = SharedString::from(b.inside.display().to_string());
        let list = theme::arrive(list, key, from, t.theme.quick);
        Some(
            div()
                .absolute()
                .left_0()
                .when_else(above, |d| d.top_0(), |d| d.bottom_0())
                .child(deferred(
                    anchored()
                        .anchor(if above {
                            Anchor::BottomLeft
                        } else {
                            Anchor::TopLeft
                        })
                        .snap_to_window_with_margin(px(8.))
                        .child(div().py(px(5.)).child(list)),
                ))
                .into_any_element(),
        )
    }
    fn beside_row(&self, n: usize, cx: &mut Cx) -> AnyElement {
        let (t, b) = (look(), &self.beside);
        let Some(path) = b.fits.get(n).and_then(|n| b.rows.get(*n)) else {
            return div().into_any_element();
        };
        let on = b.cursor == n;
        let (hover, title) = (t.hover, paths::shown(path));
        let (to, tab, menu) = (path.clone(), path.clone(), path.clone());
        row()
            .id(n)
            .role(Role::ListBoxOption)
            .aria_selected(on)
            .aria_label(title.clone())
            .h(px(ROW))
            .w_full()
            .px(px(8.))
            .gap(px(7.))
            .rounded(theme::round(6.))
            .text_color(if on { t.chosen } else { t.ink })
            .when(on, |d| d.bg(t.selection))
            .when(!on, |d| d.hover(move |s| s.bg(hover)))
            .child(symbol_in(
                16.,
                "folder",
                11.,
                if on { t.chosen } else { t.accent },
            ))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .when(*path == b.here, |d| {
                let ink = if on { t.chosen_soft } else { t.soft };
                d.child(symbol_in(12., "checkmark", 9., ink))
            })
            .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                app.pick_beside(to.clone(), e.modifiers().platform, w, cx)
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, _, cx| app.new_tab_behind(tab.clone(), cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.dismiss(w, cx);
                    app.path_menu(app.beside.pane, menu.clone(), w, cx)
                }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn names_that_begin_so_come_first() {
        let all = ["Archive", "my-archive", "Árbol", "docs"].map(|n| Path::new("/x").join(n));
        assert_eq!(fitting(&all, "ar"), [0, 2, 1]);
        assert_eq!(fitting(&all, "DOC"), [3]);
        assert_eq!(fitting(&all, ""), [0, 1, 2, 3]);
        assert!(fitting(&all, "z").is_empty());
    }
}
