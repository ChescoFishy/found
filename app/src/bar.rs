//! The strip of a pane: where you are, what is chosen, and how large icons are.
//! Every step of the path can be clicked, dropped on and typed over.
use super::*;
use locale::trf;
use theme::{Look, look};
use view::*;

struct Step {
    path: PathBuf,
    name: String,
    symbol: Option<&'static str>,
}
/// Starts at your home folder or the disk, whichever is closer. Reads nothing:
/// some of these folders make macOS ask you first.
fn steps(path: &Path) -> Vec<Step> {
    let home = home();
    let mut steps = vec![];
    for folder in path.ancestors() {
        let (name, symbol) = if folder == home {
            (tr("Home"), Some("house"))
        } else if folder == Path::new("/") {
            (name(folder), Some("internaldrive"))
        } else if folder.parent() == Some(Path::new("/Volumes")) {
            (name(folder), Some("externaldrive"))
        } else {
            (paths::shown(folder), None)
        };
        steps.push(Step {
            path: folder.to_owned(),
            name,
            symbol,
        });
        if symbol.is_some() {
            break;
        }
    }
    steps.reverse();
    steps
}
const CHEVRON: f32 = 9.;
const MORE: f32 = 24.;
/// Which steps fit: how many after the first are folded away, and whether the
/// first is folded with them. The nearer a folder, the more it says.
fn fold(widths: &[f32], room: f32) -> (usize, bool) {
    let [first, middle @ .., last] = widths else {
        return (0, false);
    };
    let whole = |w: &[f32]| w.iter().map(|w| w + CHEVRON).sum::<f32>();
    let left = room - first - last - CHEVRON;
    if whole(middle) <= left {
        return (0, false);
    }
    let left = left - MORE - CHEVRON;
    if left < 0. {
        return (middle.len(), true);
    }
    let folded = (0..=middle.len())
        .find(|n| whole(&middle[*n..]) <= left)
        .unwrap_or(middle.len());
    (folded, false)
}

impl Browser {
    pub fn pane_bar(&self, i: usize, w: &Window, cx: &mut Cx) -> AnyElement {
        let p = &self.panes[i];
        let t = look();
        let b = &t.theme.bar;
        let active = self.active == i;
        let two = self.panes.len() == 2;
        let editing = active && self.panel == "Go to Folder";
        let paste = self.clip.files > 0 && !editing;
        let slider = p.opts.mode == 0 && p.query.is_empty() && p.width >= 400. && !editing;
        let status = if editing { None } else { Some(self.status(i)) };
        let words = status.as_ref().map_or(0., |(text, symbol)| {
            text_width(text, b.size, FontWeight::NORMAL, t, w)
                + if symbol.is_empty() { 0. } else { 18. }
        });
        let fixed = 24.
            + 34.
            + if slider { 102. } else { 0. }
            + if paste && p.width >= 460. {
                130.
            } else if paste {
                36.
            } else {
                0.
            };
        let words = words.min((p.width - fixed) * 0.6).max(0.);
        let room = p.width - 2. * b.margin - fixed - words - 12.;
        let left = if editing {
            self.path_editor(cx)
        } else {
            self.trail(i, room, w, cx)
        };
        let options = {
            let source = self.settings.source(p.base());
            let own = source != settings::Source::Global;
            let words = source.words();
            row()
                .id("view-options")
                .role(Role::Button)
                .aria_label(tr("View options"))
                .justify_center()
                .size(px(22.))
                .rounded(px(5.))
                .hover(move |s| s.bg(t.hover))
                .child(symbol(
                    "slider.horizontal.3",
                    11.,
                    if own { t.accent } else { t.soft },
                ))
                .tooltip(tip(format!("{}\n{words}", tr("View options"))))
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.activate(i, cx);
                    app.run("View Options", w, cx)
                }))
        };
        let bar = row()
            .id(("bar", i))
            .relative()
            .h(px(b.height))
            .flex_shrink_0()
            .pl(px(10.))
            .pr(px(10.))
            .gap(px(10.))
            .m(px(b.margin))
            .rounded(px(b.corner))
            .bg(t.bar)
            .font_family(t.theme.details)
            .text_size(px(b.size))
            .text_color(t.soft)
            .when(b.outlined, |d| d.border_1().border_color(t.line))
            .when(b.line && b.top, |d| d.border_b_1().border_color(t.line))
            .when(b.line && !b.top, |d| d.border_t_1().border_color(t.line))
            // Where the keyboard is, when there are two to choose from.
            .when(two && active, |d| {
                let mark = div().absolute().bg(t.accent);
                d.child(if b.corner > 0. {
                    mark.left(px(10.))
                        .right(px(10.))
                        .h(px(2.))
                        .map(|m| if b.top { m.bottom_0() } else { m.top_0() })
                } else {
                    mark.left_0()
                        .right_0()
                        .h(px(2.))
                        .map(|m| if b.top { m.bottom_0() } else { m.top_0() })
                })
            })
            .child(left)
            .when(paste, |d| {
                d.child(self.paste_button(i, p.width >= 460., cx))
            })
            .when_some(status, |d, (text, icon)| {
                d.child(
                    row()
                        .id("status")
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .flex_shrink_0()
                        .max_w(px(words + 2.))
                        .gap(px(5.))
                        .when(!icon.is_empty(), |d| d.child(symbol(icon, 11., t.soft)))
                        .child(div().truncate().child(text)),
                )
            })
            .child(options)
            .when(slider, |d| {
                let size = self.panes[i].opts.size;
                d.child(self.size_slider(("size", i), size, 90., Some(i), cx))
            });
        // What is dropped here is kept at hand, not moved.
        bar.drag_over::<drag::Drag>(move |s, _, _, _| s.bg(theme::over(t.pressed, t.bar)))
            .on_drop(cx.listener(|_, d: &drag::Drag, _, cx| {
                cx.stop_propagation();
                session::keep(d.paths(), cx)
            }))
            .on_drop(cx.listener(|_, d: &ExternalPaths, _, cx| {
                cx.stop_propagation();
                session::keep(d.0.to_vec(), cx)
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, _, cx| {
                    cx.stop_propagation();
                    app.activate(i, cx)
                }),
            )
            .into_any_element()
    }
    fn paste_button(&self, i: usize, words: bool, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let title = self.paste_title();
        row()
            .id("paste")
            .role(Role::Button)
            .aria_label(title.clone())
            .flex_shrink_0()
            .h(px(20.))
            .px(px(8.))
            .gap(px(5.))
            .rounded_full()
            .bg(t.button)
            .text_color(t.ink)
            .hover(move |s| s.bg(t.pressed))
            .child(symbol("doc.on.clipboard", 10., t.ink))
            .when(words, |d| {
                d.child(div().max_w(px(150.)).truncate().child(title.clone()))
            })
            .tooltip(tip(title))
            .on_click(cx.listener(move |app, _, w, cx| {
                app.activate(i, cx);
                app.run("Paste", w, cx)
            }))
    }
    /// `pane` is the one it belongs to, for a slider that is in one.
    pub fn size_slider(
        &self,
        id: impl Into<ElementId>,
        size: f32,
        width: f32,
        pane: Option<usize>,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let part = (size - 40.) / 160.;
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let seen = bounds.clone();
        let app = cx.entity();
        let by = |step: f32| {
            let app = app.clone();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                app.update(cx, |app, cx| {
                    if let Some(i) = pane {
                        app.activate(i, cx)
                    }
                    app.resize_icons(size + step, cx)
                })
            }
        };
        row()
            .id(id)
            .role(Role::Slider)
            .aria_label(tr("Icon size"))
            .aria_numeric_value(size.into())
            .aria_min_numeric_value(40.)
            .aria_max_numeric_value(200.)
            .on_a11y_action(AccessibleAction::Increment, by(16.))
            .on_a11y_action(AccessibleAction::Decrement, by(-16.))
            .relative()
            .w(px(width))
            .h(px(20.))
            .flex_shrink_0()
            .child(
                canvas(move |b, _, _| seen.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .child(div().w_full().h(px(3.)).rounded_full().bg(t.pressed))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .h(px(3.))
                    .top(px(8.5))
                    .w(relative(part))
                    .rounded_full()
                    .bg(t.accent),
            )
            .child(
                div()
                    .absolute()
                    .left(px(part * (width - 12.)))
                    .top(px(4.))
                    .size(px(12.))
                    .rounded_full()
                    .bg(rgb(0xFFFFFF))
                    .shadow_sm()
                    .border_1()
                    .border_color(t.line),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(i) = pane {
                        app.activate(i, cx)
                    }
                    let track = bounds.get();
                    app.grab = Some(Grab::IconSize(track));
                    let part = (e.position.x - track.left()) / track.size.width;
                    app.resize_icons(settings::size_at(part), cx)
                }),
            )
    }
    /// "2 of 30 selected · 4 MB", what was just done, or what is going on.
    fn status(&self, i: usize) -> (String, &'static str) {
        let p = &self.panes[i];
        if self.active == i
            && let Some((text, symbol)) = &self.message
        {
            return (text.clone(), symbol);
        }
        let n = p.rows.len();
        let mut parts = vec![];
        if p.selected.is_empty() {
            parts.push(if p.loading && !p.query.is_empty() {
                trf("Searching… %@", &[&locale::count(n)])
            } else if p.error.is_some() || p.loading && n == 0 {
                String::new()
            } else {
                locale::count(n)
            })
        } else {
            parts.push(trf("%1$d of %2$d selected", &[&p.selected.len(), &n]));
            if p.picked.sized {
                parts.push(platform::bytes(Some(p.picked.bytes)).to_string())
            }
        }
        if p.width >= 640.
            && let Some(free) = self.free
            && self.active == i
        {
            parts.push(trf("%@ available", &[&platform::bytes(Some(free))]))
        }
        parts.retain(|p| !p.is_empty());
        (parts.join(" · "), "")
    }
    fn trail(&self, i: usize, room: f32, w: &Window, cx: &mut Cx) -> AnyElement {
        let p = &self.panes[i];
        let t = look();
        let b = &t.theme.bar;
        let target = self.target(i);
        let strong = self.active == i || self.panes.len() == 1;
        let steps = steps(&target);
        let last = steps.len() - 1;
        // Houses and disks are wider than letters are high.
        let sign = b.size + 5.;
        let widths: Vec<_> = steps
            .iter()
            .enumerate()
            .map(|(j, s)| {
                let named = s.symbol.is_none() || j == last;
                let weight = if j == last && strong {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                };
                let text = if named {
                    text_width(&s.name, b.size, weight, t, w)
                } else {
                    0.
                };
                let icon = match s.symbol {
                    Some(_) if named => sign + 4.,
                    Some(_) => sign,
                    None => 0.,
                };
                (text + icon + 13.).min(if j == last { 260. } else { 150. })
            })
            .collect();
        let (folded, first_too) = fold(&widths, room);
        let hidden: Vec<PathBuf> = steps[usize::from(!first_too)..]
            .iter()
            .take(folded + usize::from(first_too))
            .map(|s| s.path.clone())
            .collect();
        let mark = || {
            if b.slash {
                row()
                    .w(px(CHEVRON))
                    .flex_shrink_0()
                    .justify_center()
                    .text_color(t.faint)
                    .child("/")
            } else {
                symbol_in(CHEVRON, "chevron.right", 7.5, t.soft)
            }
        };
        let base = p.path().to_owned();
        let mut line = row()
            .id("trail")
            .role(Role::Navigation)
            .aria_label(tr("Path"))
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden();
        let mut started = false;
        for (j, step) in steps.into_iter().enumerate() {
            let is_hidden = hidden.contains(&step.path);
            if is_hidden && hidden[0] != step.path {
                continue;
            }
            if started {
                line = line.child(mark())
            }
            started = true;
            if is_hidden {
                let inside = hidden.clone();
                line = line.child(
                    row()
                        .id("more")
                        .role(Role::Button)
                        .aria_label(tr("Enclosing folders"))
                        .w(px(MORE))
                        .h(px(20.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded(px(b.step_corner))
                        .hover(move |s| s.bg(t.hover))
                        .child("…")
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.activate(i, cx);
                            let mut m = context::Choices::default();
                            for path in inside.iter().rev().cloned() {
                                let icon = Some(platform::Mark::Symbol("folder"));
                                let title = paths::shown(&path);
                                m.line(title, true, Some(false), icon, move |app, w, cx| {
                                    if w.modifiers().platform {
                                        app.new_tab(path, cx)
                                    } else {
                                        app.go(path, cx)
                                    }
                                });
                            }
                            m.open(w, cx)
                        })),
                );
                continue;
            }
            let named = step.symbol.is_none() || j == last;
            let is_last = j == last;
            let color = if is_last && strong { t.ink } else { t.soft };
            let (path, tab, menu) = (step.path.clone(), step.path.clone(), step.path.clone());
            let folder = base.clone();
            let crumb = row()
                .id(("step", j))
                .role(Role::Link)
                .aria_label(step.name.clone())
                .h(px(20.))
                .px(px(6.))
                .gap(px(4.))
                .max_w(px(widths[j]))
                .when_else(is_last, |d| d.min_w_0(), |d| d.flex_shrink_0())
                .rounded(px(b.step_corner))
                .when(b.plates, |d| d.bg(t.hover))
                .hover(move |s| s.bg(if b.plates { t.pressed } else { t.hover }))
                .text_color(color)
                .when(is_last && strong, |d| d.font_weight(FontWeight::MEDIUM))
                .when_some(step.symbol, |d, s| {
                    d.child(symbol_in(sign, s, b.size, color))
                })
                .when(named, |d| {
                    d.child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis_middle()
                            .child(step.name),
                    )
                })
                .tooltip(tip(paths::short(&step.path)))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |app, _, _, cx| app.new_tab_behind(tab.clone(), cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.path_menu(i, menu.clone(), w, cx)
                    }),
                )
                .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    app.activate(i, cx);
                    if e.modifiers().platform {
                        app.new_tab(path.clone(), cx)
                    } else if is_last && path == folder {
                        app.run("Go to Folder…", w, cx)
                    } else {
                        app.go(path.clone(), cx)
                    }
                }));
            line = line.child(drag::target(crumb, step.path, cx))
        }
        let menu = target;
        line.child(
            div()
                .id("edit-path")
                .flex_1()
                .min_w_0()
                .h_full()
                .cursor_text()
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.path_menu(i, menu.clone(), w, cx)
                    }),
                )
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.activate(i, cx);
                    app.run("Go to Folder…", w, cx)
                })),
        )
        .into_any_element()
    }
    /// The path as text in place of its steps, with folders that match above.
    fn path_editor(&self, cx: &mut Cx) -> AnyElement {
        let t = look();
        let copied = self.clip.text;
        row()
            .relative()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .child(field(&self.input).h(px(20.)).flex_1().min_w_0())
            .when(self.edit.missing, |d| {
                d.child(
                    div()
                        .text_color(rgb(0xE0383E))
                        .flex_shrink_0()
                        .child(tr("Not found")),
                )
            })
            .when(copied, |d| {
                d.child(
                    button(tr("Paste and Go"), "Paste and Go", cx)
                        .h(px(20.))
                        .text_size(px(11.)),
                )
            })
            .child(button(tr("Go"), "Accept", cx).h(px(20.)).text_size(px(11.)))
            .children((!self.edit.options.is_empty()).then(|| {
                let above = !t.theme.bar.top;
                let list = col()
                    .id("suggestions")
                    .role(Role::ListBox)
                    .aria_label(tr("Folders"))
                    .occlude()
                    .min_w(px(280.))
                    .p(px(4.))
                    .rounded(px(9.))
                    .bg(t.panel)
                    .border_1()
                    .border_color(t.line)
                    .shadow_lg()
                    .children(
                        self.edit
                            .options
                            .iter()
                            .take(8)
                            .enumerate()
                            .map(|(n, path)| {
                                let to = path.clone();
                                let on = self.edit.option == Some(n);
                                row()
                                    .id(("suggestion", n))
                                    .role(Role::ListBoxOption)
                                    .aria_selected(on)
                                    .aria_label(name(path))
                                    .h(px(24.))
                                    .px(px(7.))
                                    .gap(px(6.))
                                    .rounded(px(5.))
                                    .text_size(px(12.))
                                    .text_color(if on { t.chosen } else { t.ink })
                                    .when(on, |d| d.bg(t.selection))
                                    .when(!on, |d| d.hover(move |s| s.bg(t.hover)))
                                    .child(symbol(
                                        "folder",
                                        11.,
                                        if on { t.chosen } else { t.accent },
                                    ))
                                    .child(div().truncate().child(name(path)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |app, _, w, cx| {
                                            cx.stop_propagation();
                                            app.dismiss(w, cx);
                                            app.go(to.clone(), cx)
                                        }),
                                    )
                            }),
                    );
                div()
                    .absolute()
                    .left_0()
                    .when_else(above, |d| d.bottom(px(26.)), |d| d.top(px(26.)))
                    .child(deferred(list))
            }))
            .into_any_element()
    }
    /// The folder the path, pasting and new items mean: in columns that is
    /// the one folder that is chosen.
    pub fn target(&self, i: usize) -> PathBuf {
        let p = &self.panes[i];
        let one = p.selected.iter().next().filter(|_| p.selected.len() == 1);
        match (one, &p.after) {
            (Some(one), Some(level)) if level.path == *one => one.clone(),
            (Some(one), _) if !p.query.is_empty() => one.clone(),
            _ => p.path().to_owned(),
        }
    }
}
pub fn text_width(text: &str, size: f32, weight: FontWeight, t: &Look, w: &Window) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight,
            ..font(t.theme.details)
        },
        color: t.ink.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let text = SharedString::from(text.replace('\n', " "));
    f32::from(
        w.text_system()
            .shape_line(text, px(size), &[run], None)
            .width,
    )
    .ceil()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn a_path_starts_close_to_you() {
        let h = home();
        assert_eq!(steps(&h.join("a/b")).len(), 3);
        assert_eq!(steps(&h)[0].symbol, Some("house"));
        assert_eq!(steps(Path::new("/usr/bin")).len(), 3);
        assert_eq!(steps(Path::new("/")).len(), 1);
        let disk = steps(Path::new("/Volumes/Disk/a"));
        assert_eq!(disk[0].symbol, Some("externaldrive"));
        assert_eq!(disk.len(), 2);
    }
    #[::core::prelude::v1::test]
    fn steps_fold_from_the_far_end() {
        let widths = [20., 50., 50., 50., 60.];
        assert_eq!(fold(&widths, 500.), (0, false));
        // The last two, the menu and the start fit.
        assert_eq!(fold(&widths, 250.), (1, false));
        assert_eq!(fold(&widths, 200.), (2, false));
        assert_eq!(fold(&widths, 90.), (3, true));
        assert_eq!(fold(&widths[..1], 5.), (0, false));
    }
}
