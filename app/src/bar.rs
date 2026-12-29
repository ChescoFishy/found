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
    let home = home_dir();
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
/// The folders of the path as it is shown, the outermost first.
pub fn way(path: &Path) -> Vec<PathBuf> {
    steps(path).into_iter().map(|s| s.path).collect()
}
const CHEVRON: f32 = 9.;
const MORE: f32 = 24.;
/// At either side of the word on the button that takes back what is said.
const UNDO_PAD: f32 = 8.;
/// Below this a pane has room for its path or for what it says, not for both.
pub const NARROW: f32 = 340.;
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

impl Look {
    /// Keep the pane, popovers and theme samples on the same geometry.
    pub fn path_bar(&self) -> theme::Bar {
        let b = &self.theme.bar;
        if self.pill_path {
            let height = b.height.max(32.);
            theme::Bar {
                height,
                margin: b.margin.max(8.),
                corner: height / 2.,
                step_corner: 10.,
                line: false,
                // Some themes use the same color for the bar and window.
                outlined: b.outlined || b.corner < b.height / 2.,
                ..*b
            }
        } else if b.corner >= b.height / 2. {
            theme::Bar {
                margin: 0.,
                corner: 0.,
                line: true,
                step_corner: 5.,
                ..*b
            }
        } else {
            theme::Bar { ..*b }
        }
    }
}

impl Browser {
    pub fn pane_bar(&mut self, i: usize, w: &Window, cx: &mut Cx) -> AnyElement {
        let p = &self.panes[i];
        let t = look();
        let b = t.path_bar();
        let extra = t.theme.chrome.status_height;
        let stacked = extra > 0.;
        let active = self.active == i;
        let two = self.panes.len() == 2;
        let soft = if two && active {
            t.active_soft()
        } else {
            t.soft
        };
        let editing = active && self.panel == "Go to Folder";
        let message = active && self.message.is_some();
        let paste = (self.clip.files > 0
            && self.can_paste(i)
            && !editing
            && p.width >= if message { 300. } else { 180. })
        .then(|| self.paste_title());
        let slider = p.opts.mode == 0 && !p.searching() && p.width >= 400. && !editing;
        let undo = (message && !editing && self.offers_undo(cx)).then(|| tr("Undo"));
        // For a moment the path makes room for what a narrow pane has to say.
        let alone = message && !stacked && !editing && p.width < NARROW;
        let actions =
            !editing && !message && !p.selected.is_empty() && matches!(self.panel, "" | "Find");
        let label = tr("Actions");
        let status = if editing { None } else { Some(self.status(i)) };
        let status = status.map(|(text, symbol)| (text, if alone { "" } else { symbol }));
        let words = status.as_ref().map_or(0., |(text, symbol)| {
            text_width(text, b.size, FontWeight::NORMAL, &t, w)
                + if symbol.is_empty() { 0. } else { 18. }
        });
        let padding = if t.pill_path {
            12.
        } else if stacked {
            9.
        } else {
            10.
        };
        let inner = p.width - 2. * (b.margin + padding + f32::from(b.outlined)) - f32::from(i == 1);
        // View options and each optional control include their preceding gap.
        let paste_width = paste.as_ref().map_or(0., |title| {
            if p.width >= 460. {
                43. + text_width(title, b.size, FontWeight::NORMAL, &t, w).min(150.)
            } else {
                38.
            }
        });
        let undo_width = undo.as_ref().map_or(0., |title| {
            text_width(title, b.size, FontWeight::MEDIUM, &t, w) + UNDO_PAD * 2. + 10.
        });
        let tools = (!editing)
            .then(|| self.run_tools(i, b.size, w, cx))
            .flatten();
        let tools = tools.filter(|_| !alone);
        let tools_width = tools.as_ref().map_or(0., |tools| tools.width + 10.);
        // What was done says more than the word on the button.
        let small = undo.is_some() && alone && words + undo_width + 12. > inner;
        let undo_width = if small { 34. } else { undo_width };
        let spare = inner - paste_width - if slider && !stacked { 100. } else { 0. } - 142.;
        let branch = (!editing && !alone && spare >= 24.)
            .then(|| self.git_strip(i, spare, b.size, w, cx))
            .flatten();
        let (branch, branch_width) = match branch {
            Some((strip, width)) => (Some(strip), width + 10.),
            None => (None, 0.),
        };
        let fixed = if alone { 0. } else { 32. }
            + branch_width
            + paste_width
            + tools_width
            + if stacked { 0. } else { undo_width }
            + if slider { 100. } else { 0. };
        // The menu belongs to the selection in this pane. Preserve the path
        // and count first, then fit the label or just the menu symbol.
        let spare = if stacked {
            inner - if slider { 200. } else { 0. }
        } else {
            inner - fixed
        };
        let full = text_width(&label, b.size, FontWeight::NORMAL, &t, w) + 42.;
        let actions_width = if !actions || spare < 160. {
            0.
        } else if spare >= 240. + full {
            full
        } else {
            36.
        };
        let fixed = fixed + if stacked { 0. } else { actions_width };
        let available = inner - fixed - 12.;
        let words = if stacked {
            let sides = if slider { 200. } else { 0. };
            words
                .min(inner - sides - undo_width - actions_width)
                .max(0.)
        } else {
            words
                .min(available * if alone { 1. } else { 0.6 })
                .min(available - if message { 0. } else { 60. })
                .max(0.)
        };
        let status = status.filter(|_| words > 0.);
        let room = if stacked {
            inner - 32. - branch_width - paste_width - tools_width
        } else if status.is_some() {
            available - words
        } else {
            inner - fixed
        };
        let wide = p.width >= 460.;
        let source = self.settings.source(p.base());
        let left = if editing {
            self.path_editor(room, cx)
        } else if alone {
            div().flex_1().into_any_element()
        } else if p.find.projects && p.selected.len() != 1 {
            row()
                .flex_1()
                .min_w_0()
                .gap(px(6.))
                .child(symbol(projects::PROJECTS, 12., soft))
                .child(div().truncate().child(tr("Projects")))
                .into_any_element()
        } else {
            self.trail(i, room, w, cx)
        };
        let options = {
            let own = source != settings::Source::Global;
            let words = source.words();
            row()
                .id("view-options")
                .role(Role::Button)
                .aria_label(tr("View options"))
                .justify_center()
                .size(px(22.))
                .rounded(theme::round(5.))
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
                .highlight(rgba(0), t.hover, false)
        };
        let bar = row()
            .id(("bar", i))
            .relative()
            // Which of the two has the keyboard has to be seen from the corner
            // of an eye.
            .when(two && active, |d| {
                let tint = div().absolute().inset_0().rounded(px(b.corner));
                d.child(tint.bg(t.active_tint()))
            })
            .h(px(b.height + extra))
            .when(stacked, |d| d.pb(px(extra + 1.)).group("path-bar"))
            .flex_shrink_0()
            .px(px(padding))
            .gap(px(10.))
            .m(px(b.margin))
            .rounded(px(b.corner))
            .bg(t.bar_fill())
            .font_family(t.theme.details)
            .text_size(px(b.size))
            .text_color(soft)
            .when(b.outlined, |d| d.border_1().border_color(t.line))
            .when(b.line && b.top, |d| d.border_b_1().border_color(t.divider))
            .when(b.line && !b.top, |d| d.border_t_1().border_color(t.divider))
            // Where the keyboard is, when there are two to choose from.
            .when(two && active, |d| {
                let mark = div().absolute().bg(t.accent);
                d.child(
                    mark.left(px(b.corner))
                        .right(px(b.corner))
                        .h(px(2.))
                        .map(|m| if b.top { m.bottom_0() } else { m.top_0() }),
                )
            })
            .children(branch)
            .child(left)
            .when_some(tools, |d, tools| d.child(self.run_tools_view(i, tools, cx)))
            .when_some(paste, |d, title| {
                d.child(theme::arrive(
                    self.paste_button(i, title, wide, cx),
                    "paste-in",
                    point(3., 0.),
                    t.theme.quick,
                ))
            });
        let actions = (actions_width > 0.).then(|| {
            let help = tr("Actions for Selected Items");
            let pressed = t.pressed;
            row()
                .id(("selection-actions", i))
                .role(Role::Button)
                .aria_label(help.clone())
                .tooltip(tip(help))
                .flex_shrink_0()
                .w(px(actions_width - 10.))
                .h(px(if stacked { 17. } else { 22. }))
                .justify_center()
                .gap(px(5.))
                .rounded(theme::pill())
                .bg(t.button)
                .text_color(t.ink)
                .hover(move |s| s.bg(pressed))
                .when_else(
                    actions_width == full,
                    |d| d.child(label).child(symbol("chevron.down", 9., t.ink)),
                    |d| d.child(symbol("ellipsis", 12., t.ink)),
                )
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.leave_field(w, cx);
                    app.activate(i, cx);
                    app.file_menu(w, cx)
                }))
        });
        let status = status.map(|(text, icon)| {
            let status = row()
                .id("status")
                .role(Role::Status)
                .aria_label(text.clone())
                .map(|d| {
                    let compared = !message && self.compares(i);
                    if !compared || !self.panes[i].selected.is_empty() {
                        return d.tooltip(tip(text.clone()));
                    }
                    let said = self.compared_words(i);
                    let said = if said.is_empty() { text.clone() } else { said };
                    let d = d.tooltip(tip(said));
                    if !self.has_differences_in(i) {
                        return d;
                    }
                    let hover = t.hover;
                    d.role(Role::Button)
                        .aria_label(format!("{} · {text}", tr("Select Differences")))
                        .text_color(t.accent_text)
                        .rounded(theme::round(4.))
                        .hover(move |s| s.bg(hover))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.activate(i, cx);
                            app.run("Select Differences", w, cx)
                        }))
                })
                .flex_shrink_0()
                .max_w(px(words + 2.))
                .gap(px(5.))
                .when(!icon.is_empty(), |d| d.child(symbol(icon, 11., soft)))
                .child(div().truncate().child(text));
            if message {
                theme::arrive(status, ("news", self.news), point(0., 3.), t.theme.quick)
            } else {
                status.into_any_element()
            }
        });
        let undo = undo.map(|title| {
            let pressed = t.pressed;
            row()
                .id("undo-this")
                .role(Role::Button)
                .aria_label(title.clone())
                .flex_shrink_0()
                .h(px(if stacked { 17. } else { 20. }))
                .when_else(
                    small,
                    |d| d.w(px(24.)).justify_center(),
                    |d| d.px(px(UNDO_PAD)),
                )
                .rounded(theme::pill())
                .bg(t.button)
                .text_color(t.ink)
                .font_weight(FontWeight::MEDIUM)
                .hover(move |s| s.bg(pressed))
                .map(|d| {
                    if small {
                        d.child(symbol("arrow.uturn.backward", 11., t.ink))
                    } else {
                        d.child(title)
                    }
                })
                .tooltip(tip(format!(
                    "{} {}",
                    tr("Undo"),
                    menu::shortcut("Undo", &self.settings.shortcuts)
                )))
                .on_click(cx.listener(|app, _, _, cx| app.take_offer(cx)))
        });
        let slider = slider
            .then(|| self.size_slider(("size", i), self.panes[i].opts.size, 90., Some(i), cx));
        let bar = if stacked {
            bar.child(
                div()
                    .invisible()
                    .group_hover("path-bar", |s| s.visible())
                    .child(options),
            )
            .child(
                row()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(extra + 0.5))
                    .justify_center()
                    .when(b.line, |d| {
                        d.border_t(px(0.5)).border_color(
                            if t.dark && t.dividers == theme::Dividers::Soft {
                                rgb(0)
                            } else {
                                t.divider
                            },
                        )
                    })
                    .gap(px(8.))
                    .children(status)
                    .children(actions)
                    .children(undo)
                    .when_some(slider, |d, slider| {
                        d.child(div().absolute().right(px(12.)).child(slider))
                    }),
            )
        } else {
            bar.children(status)
                .children(actions)
                .children(undo)
                .when(!alone, |d| d.child(options))
                .children(slider)
        };
        // What is dropped here is kept at hand, not moved.
        let tint = theme::over(t.pressed, t.bar);
        session::shelf_receiver(
            bar.drag_over::<drag::Drag>(move |s, _, _, _| s.bg(tint))
                .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(tint)),
            cx,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.activate(i, cx)
            }),
        )
        .into_any_element()
    }
    fn paste_button(&self, i: usize, title: String, words: bool, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let pressed = t.pressed;
        row()
            .id("paste")
            .role(Role::Button)
            .aria_label(title.clone())
            .flex_shrink_0()
            .h(px(20.))
            .px(px(8.))
            .gap(px(5.))
            .rounded(theme::pill())
            .bg(t.button)
            .text_color(t.ink)
            .hover(move |s| s.bg(pressed))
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
        let part = ((size - 40.) / 160.).clamp(0., 1.);
        let kind = Slider::IconSize(pane);
        let focused = self.active_slider == Some(kind);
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
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| seen.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children(track(part, width, focused))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if let Some(i) = pane {
                        app.activate(i, cx)
                    }
                    app.active_slider = Some(kind);
                    let track = bounds.get();
                    if track.size.width > px(0.) {
                        app.grab = Some(Grab::IconSize(track));
                        let part = slider_part(e.position.x, track);
                        app.resize_icons(settings::size_at(part), cx)
                    }
                    cx.notify()
                }),
            )
    }
    pub fn zoom_slider(
        &self,
        id: impl Into<ElementId>,
        zoom: f32,
        width: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let span = settings::ZOOM_MAX - settings::ZOOM_MIN;
        let part = ((zoom - settings::ZOOM_MIN) / span).clamp(0., 1.);
        let focused = self.active_slider == Some(Slider::Zoom);
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let seen = bounds.clone();
        let app = cx.entity();
        let by = |step: f32| {
            let app = app.clone();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                app.update(cx, |app, cx| app.set_zoom(zoom + step, true, cx))
            }
        };
        row()
            .id(id)
            .role(Role::Slider)
            .aria_label(tr("Zoom"))
            .aria_numeric_value((zoom * 100.).round().into())
            .aria_min_numeric_value((settings::ZOOM_MIN * 100.).into())
            .aria_max_numeric_value((settings::ZOOM_MAX * 100.).into())
            .on_a11y_action(AccessibleAction::Increment, by(0.1))
            .on_a11y_action(AccessibleAction::Decrement, by(-0.1))
            .relative()
            .w(px(width))
            .h(px(20.))
            .flex_shrink_0()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| seen.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children(track(part, width, focused))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    app.active_slider = Some(Slider::Zoom);
                    let track = bounds.get();
                    if track.size.width > px(0.) {
                        app.grab = Some(Grab::Zoom(track));
                        let part = slider_part(e.position.x, track);
                        app.set_zoom(settings::zoom_at(part), false, cx)
                    }
                    cx.notify()
                }),
            )
    }
    /// A slider in steps, for how much of something there is.
    pub fn level_slider(
        &self,
        kind: Slider,
        label: String,
        level: u8,
        width: f32,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let part = f32::from(level) / f32::from(theme::STEPS);
        let focused = self.active_slider == Some(kind);
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
        let seen = bounds.clone();
        let app = cx.entity();
        let to = |level: u8| {
            let app = app.clone();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                app.update(cx, |app, cx| app.set_level(kind, level, true, cx))
            }
        };
        row()
            .id(SharedString::from(label.clone()))
            .role(Role::Slider)
            .aria_label(label)
            .aria_numeric_value(level.into())
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(theme::STEPS.into())
            .on_a11y_action(AccessibleAction::Increment, to(level.saturating_add(1)))
            .on_a11y_action(AccessibleAction::Decrement, to(level.saturating_sub(1)))
            .relative()
            .w(px(width))
            .h(px(20.))
            .flex_shrink_0()
            .cursor_pointer()
            .child(
                canvas(move |b, _, _| seen.set(b), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children(track(part, width, focused))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    app.active_slider = Some(kind);
                    let track = bounds.get();
                    if track.size.width > px(0.) {
                        app.grab = Some(Grab::Level(kind, track));
                        let part = slider_part(e.position.x, track);
                        app.set_level(kind, theme::level_at(part), false, cx)
                    }
                    cx.notify()
                }),
            )
    }
    /// Handles arrow keys (and Home/End/Escape/Tab) for any active or visible slider.
    pub fn slider_key(&mut self, k: &Keystroke, cx: &mut Cx) -> bool {
        let m = k.modifiers;
        if m.platform || m.control || m.alt {
            return false;
        }
        let key = k.key.as_str();
        if self.page == Some("Views") && key == "tab" {
            self.active_slider = Some(match self.active_slider {
                Some(Slider::IconSize(None)) => Slider::Zoom,
                Some(Slider::Zoom) => Slider::IconSize(None),
                _ if m.shift => Slider::Zoom,
                _ => Slider::IconSize(None),
            });
            cx.notify();
            return true;
        }
        if self.adjusts_theme() && key == "tab" {
            let rows = self.chosen_look().rows != theme::Rows::Plain;
            self.active_slider = Some(match self.active_slider {
                Some(Slider::Gradient) if rows => Slider::RowContrast,
                Some(Slider::RowContrast) => Slider::Gradient,
                _ if rows && !m.shift => Slider::RowContrast,
                _ => Slider::Gradient,
            });
            cx.notify();
            return true;
        }
        let target = if let Some(slider) = self.active_slider {
            let valid = match slider {
                Slider::IconSize(None) => {
                    self.page == Some("Views")
                        || self.panel == "View Options"
                            && self.view_on_offer() == 0
                }
                Slider::IconSize(Some(i)) => {
                    self.page.is_none()
                        && self.panel.is_empty()
                        && self
                            .panes
                            .get(i)
                            .is_some_and(|p| p.opts.mode == 0 && !p.searching())
                }
                Slider::RowContrast => {
                    self.adjusts_theme() && self.chosen_look().rows != theme::Rows::Plain
                }
                Slider::Gradient => self.adjusts_theme(),
                Slider::Zoom => {
                    self.page == Some("Views")
                        || self.panel == "View Options"
                            && self.view_on_offer() != 0
                }
            };
            if valid {
                Some(slider)
            } else {
                self.active_slider = None;
                None
            }
        } else {
            None
        };
        let target = target.or_else(|| {
            (self.panel == "View Options" && matches!(key, "left" | "right")).then(|| {
                let slider = if self.view_on_offer() == 0 {
                    Slider::IconSize(None)
                } else {
                    Slider::Zoom
                };
                self.active_slider = Some(slider);
                slider
            })
        });
        let Some(slider) = target else {
            return false;
        };
        match key {
            "left" | "down" | "right" | "up" | "home" | "end" => {
                let inc = matches!(key, "right" | "up");
                match slider {
                    Slider::IconSize(pane) => {
                        let current = if self.page.is_some() {
                            self.settings.base.size
                        } else if self.panel == "View Options" {
                            self.settings.get(self.pane().base()).size
                        } else if let Some(i) = pane {
                            self.activate(i, cx);
                            self.panes[i].opts.size
                        } else {
                            return false;
                        };
                        let step = if m.shift { 2. } else { 8. };
                        let next = match key {
                            "home" => 40.,
                            "end" => 200.,
                            _ if inc => current + step,
                            _ => current - step,
                        };
                        self.resize_icons(next.round(), cx);
                    }
                    Slider::RowContrast | Slider::Gradient => {
                        let t = self.chosen_look();
                        let now = if slider == Slider::Gradient {
                            t.gradient
                        } else {
                            t.row_contrast
                        };
                        let next = match key {
                            "home" => 0,
                            "end" => theme::STEPS,
                            _ if inc => now + 1,
                            _ => now.saturating_sub(1),
                        };
                        self.set_level(slider, next, true, cx);
                    }
                    Slider::Zoom => {
                        let step = if m.shift { 0.01 } else { 0.05 };
                        let raw = match key {
                            "home" => settings::ZOOM_MIN,
                            "end" => settings::ZOOM_MAX,
                            _ if inc => self.settings.zoom + step,
                            _ => self.settings.zoom - step,
                        };
                        let next = (raw * 100.).round() / 100.;
                        self.set_zoom(next, true, cx);
                    }
                }
                true
            }
            "enter" => {
                self.active_slider = None;
                cx.notify();
                true
            }
            "escape" if self.panel != "View Options" => {
                self.active_slider = None;
                cx.notify();
                true
            }
            _ => false,
        }
    }
    /// Floating zoom control over the main file panel while zooming.
    pub fn zoom_bar(&self, i: usize, cx: &mut Cx) -> Option<AnyElement> {
        if self.zoom_bar != Some(i) {
            return None;
        }
        let t = look();
        let p = &self.panes[i];
        let icons = p.opts.mode == 0 && !p.searching();
        let (label, can_out, can_in, is_default) = if icons {
            let size = p.opts.size.round() as u32;
            (
                format!("{size} px"),
                p.opts.size > 40.5,
                p.opts.size < 199.5,
                (p.opts.size - 72.).abs() <= 0.5,
            )
        } else {
            let pct = (self.settings.zoom * 100.).round() as u32;
            (
                format!("{pct}%"),
                self.settings.zoom > settings::ZOOM_MIN + 0.01,
                self.settings.zoom < settings::ZOOM_MAX - 0.01,
                (self.settings.zoom - 1.0).abs() <= 0.01,
            )
        };
        let (hover, pressed) = (t.hover, t.pressed);
        let step_btn = |id: &'static str,
                        icon: &'static str,
                        cmd: &'static str,
                        on: bool,
                        tip_key: &'static str| {
            row()
                .id((id, i))
                .role(Role::Button)
                .aria_label(tr(tip_key))
                .justify_center()
                .size(px(22.))
                .rounded(theme::pill())
                .child(symbol(icon, 10., if on { t.ink } else { t.faint }))
                .when(on, |d| {
                    d.hover(move |s| s.bg(hover))
                        .active(move |s| s.bg(pressed))
                        .tooltip(tip(tr(tip_key)))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.activate(i, cx);
                            app.run(cmd, w, cx)
                        }))
                })
        };
        let pill = row()
            .id(("zoom-pill", i))
            .occlude()
            .h(px(30.))
            .px(px(5.))
            .gap(px(2.))
            .rounded(theme::pill())
            .bg(t.panel)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .font_family(t.theme.details)
            .text_size(px(12.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(|app, hovered: &bool, _, cx| {
                app.zoom_hovered = *hovered;
                if *hovered {
                    app.zoom_hide = None;
                } else {
                    app.schedule_zoom_hide(900, cx);
                }
            }))
            .child(step_btn(
                "zoom-out",
                "minus",
                "Smaller Icons",
                can_out,
                "Zoom Out",
            ))
            .child(
                row()
                    .id(("zoom-reset", i))
                    .role(Role::Button)
                    .aria_label(tr("Reset to Actual Size"))
                    .justify_center()
                    .min_w(px(48.))
                    .h(px(22.))
                    .px(px(6.))
                    .rounded(theme::pill())
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if is_default { t.soft } else { t.ink })
                    .when(!is_default, |d| {
                        d.hover(move |s| s.bg(hover))
                            .active(move |s| s.bg(pressed))
                            .tooltip(tip(tr("Reset to Actual Size")))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.activate(i, cx);
                                app.run("Actual Size", w, cx)
                            }))
                    })
                    .child(label),
            )
            .child(step_btn(
                "zoom-in",
                "plus",
                "Larger Icons",
                can_in,
                "Zoom In",
            ));
        Some(
            div()
                .absolute()
                .bottom(px(14.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(theme::arrive(
                    pill,
                    ("zoom-bar", i),
                    point(0., 6.),
                    t.theme.quick,
                ))
                .into_any_element(),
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
        if p.selected.is_empty() && self.compares(i) {
            return (self.compared(i), "");
        }
        if p.selected.is_empty() {
            parts.push(if p.loading && p.searching() && !self.choosing_filter(i) {
                trf("Searching… %@", &[&locale::count(n)])
            } else if p.find.unasked && p.searching()
                || p.error.is_some()
                || p.loading && n == 0
                || self.choosing_filter(i)
            {
                String::new()
            } else {
                locale::count(n)
            });
            parts.extend(self.gone_from(i, p.path()))
        } else {
            let stacked = look().theme.chrome.status_height > 0.;
            if p.width < NARROW && !stacked {
                // The path next to it says more than the rest would.
                let (some, all) = (p.selected.len(), n);
                return (trf("%1$@ of %2$@", &[&some, &all]), "");
            }
            parts.push(trf("%1$d of %2$d selected", &[&p.selected.len(), &n]));
            parts.extend(chosen_size(&p.picked, p.selected.len()))
        }
        if p.width >= 640.
            && let Some(free) = self.free
            && self.active == i
        {
            parts.push(trf("%@ available", &[&platform::bytes(Some(free))]))
        }
        if archive::covers(p.path()) && p.width >= NARROW {
            parts.push(if archive::is_cut(p.path()) {
                tr("incomplete, read-only")
            } else {
                tr("read-only")
            })
        }
        parts.retain(|p| !p.is_empty());
        (
            parts.join(if look().theme.chrome.status_height > 0. {
                ", "
            } else {
                " · "
            }),
            "",
        )
    }
    fn trail(&mut self, i: usize, room: f32, w: &Window, cx: &mut Cx) -> AnyElement {
        let t = look();
        let b = t.path_bar();
        let two = self.panes.len() == 2;
        let soft = if two && self.active == i {
            t.active_soft()
        } else {
            t.soft
        };
        let target = self.target(i);
        let strong = self.active == i || self.panes.len() == 1;
        let steps = steps(&target);
        let last = steps.len() - 1;
        // Houses and disks are wider than letters are high.
        let pictures = t.theme.chrome.status_height > 0.;
        let sign = if pictures { 14. } else { b.size + 5. };
        let pad = if pictures { 3. } else { 6. };
        let widths: Vec<_> = steps
            .iter()
            .enumerate()
            .map(|(j, s)| {
                let named = pictures || s.symbol.is_none() || j == last;
                let weight = if j == last && strong && !pictures {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                };
                let text = if named {
                    text_width(&s.name, b.size, weight, &t, w)
                } else {
                    0.
                };
                let icon = match s.symbol {
                    _ if pictures => sign + 4.,
                    Some(_) if named => sign + 4.,
                    Some(_) => sign,
                    None => 0.,
                };
                (text + icon + 2. * pad + 1.).min(if j == last { 260. } else { 150. })
            })
            .collect();
        let (folded, first_too) = fold(&widths, room);
        let hidden: Vec<PathBuf> = steps[usize::from(!first_too)..]
            .iter()
            .take(folded + usize::from(first_too))
            .map(|s| s.path.clone())
            .collect();
        let hover = t.hover;
        let above = !b.top;
        // What is open over the path, until an arrow it hangs on is drawn.
        let mut list = (self.panel == beside::PANEL && self.beside_in(i))
            .then(|| self.beside_list(above, cx))
            .flatten();
        let sign_between = || {
            if b.slash {
                row()
                    .w(px(CHEVRON))
                    .flex_shrink_0()
                    .justify_center()
                    .text_color(soft)
                    .child("/")
            } else {
                symbol_in(CHEVRON, "chevron.right", 7.5, soft)
            }
        };
        let base = self.panes[i].path().to_owned();
        let mut before = PathBuf::new();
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
                let inside = std::mem::take(&mut before);
                let open = self.is_beside(i, &inside);
                line = line.child(
                    row()
                        .relative()
                        .flex_shrink_0()
                        .child(sign_between())
                        .child(
                            div()
                                .id(("beside", j))
                                .role(Role::Button)
                                .aria_label(tr(beside::PANEL))
                                .aria_expanded(open)
                                .absolute()
                                .left(px(1. - pad))
                                .right_0()
                                .top(relative(0.5))
                                .mt(px(-10.))
                                .h(px(20.))
                                .occlude()
                                .rounded(px(b.step_corner))
                                .when(open, |d| d.bg(t.pressed))
                                .hover(move |s| s.bg(hover))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |app, e: &MouseDownEvent, w, cx| {
                                        cx.stop_propagation();
                                        app.press_beside(i, inside.clone(), e.position, w, cx)
                                    }),
                                ),
                        )
                        .children(if open { list.take() } else { None }),
                )
            }
            started = true;
            before = step.path.clone();
            if is_hidden {
                // The arrow behind all of these is that of the last.
                before = hidden.last().cloned().unwrap_or_default();
                let inner = hidden.iter().rev().skip(1);
                let open = inner.into_iter().any(|p| self.is_beside(i, p));
                let inside = hidden.clone();
                line = line.child(
                    row()
                        .id("more")
                        .relative()
                        .when(open, |d| d.bg(t.pressed))
                        .role(Role::Button)
                        .aria_label(tr("Enclosing folders"))
                        .w(px(MORE))
                        .h(px(20.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded(px(b.step_corner))
                        .hover(move |s| s.bg(hover))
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
                        }))
                        .children(if open { list.take() } else { None }),
                );
                continue;
            }
            let named = pictures || step.symbol.is_none() || j == last;
            let is_last = j == last;
            let color = if is_last && strong && !pictures {
                t.ink
            } else {
                soft
            };
            let (path, tab, menu) = (step.path.clone(), step.path.clone(), step.path.clone());
            let folder = base.clone();
            let crumb = row()
                .id(("step", j))
                .role(Role::Link)
                .aria_label(step.name.clone())
                .h(px(20.))
                .px(px(pad))
                .gap(px(4.))
                .max_w(px(widths[j]))
                .when_else(is_last, |d| d.min_w_0(), |d| d.flex_shrink_0())
                .rounded(px(b.step_corner))
                .text_color(color)
                .when(is_last && strong && !pictures, |d| {
                    d.font_weight(FontWeight::MEDIUM)
                })
                .when_else(
                    pictures,
                    |d| d.child(self.picture_at(&step.path, sign, cx)),
                    |d| {
                        d.when_some(step.symbol, |d, s| {
                            d.child(symbol_in(sign, s, b.size, color))
                        })
                    },
                )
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
            line = line.child(drag::target(crumb, step.path, cx).highlight(
                if b.plates { t.hover } else { rgba(0) },
                if b.plates { t.pressed } else { t.hover },
                false,
            ))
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
    fn path_editor(&self, room: f32, cx: &mut Cx) -> AnyElement {
        let t = look();
        // Keep the field usable in a narrow split pane.
        let copied = self.clip.text && room >= if self.edit.missing { 340. } else { 260. };
        row()
            .relative()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .child(
                field(&self.input)
                    .h(px(20.))
                    .flex_1()
                    .min_w_0()
                    .when(self.edit.missing, |d| d.border_color(t.danger)),
            )
            .when(
                self.edit.missing && self.edit.gone.is_none() && room > 180.,
                |d| {
                    d.child(
                        div()
                            .text_color(t.danger)
                            .flex_shrink_0()
                            .child(tr("Not found")),
                    )
                },
            )
            .when(copied, |d| {
                d.child(
                    button(tr("Paste and Go"), "Paste and Go", cx)
                        .h(px(20.))
                        .text_size(px(11.)),
                )
            })
            .child(button(tr("Go"), "Accept", cx).h(px(20.)).text_size(px(11.)))
            .children(self.path_suggestions(cx))
            .into_any_element()
    }
    /// Over the path field: where it can go on to, where one was before, or
    /// what is wrong with it.
    fn path_suggestions(&self, cx: &mut Cx) -> Option<Div> {
        let t = look();
        let e = &self.edit;
        if e.options.is_empty() {
            return None;
        }
        let hover = t.hover;
        let above = !t.theme.bar.top;
        let recent = self.input.read(cx).content == e.began;
        let visited = self.pane().history.along(false).next().is_some()
            || (e.options.iter()).any(|p| self.settings.layout.was_visited(&p.path));
        let words = match &e.gone {
            Some((name, place)) => Some(trf(
                "There is no “%1$@” in %2$@",
                &[name, &paths::short(place)],
            )),
            None => (recent && visited).then(|| tr("Recent")),
        };
        let head = words.map(|words| {
            row()
                .h(px(24.))
                .px(px(8.))
                .text_size(px(11.))
                .text_color(if e.missing { t.danger } else { t.soft })
                .child(div().truncate().child(words))
        });
        let rows = e.options.iter().take(8).enumerate().map(|(n, place)| {
            let to = place.path.clone();
            let on = e.option == Some(n);
            let title = paths::shown(&place.path);
            let parent = match place.path.parent() {
                _ if place.path == home() => "~".into(),
                parent => parent.map(paths::short).unwrap_or_default(),
            };
            let style = t.found(on);
            // Translated names have other letters than the typed ones.
            let marks = if title == name(&place.path) {
                palette::marked(&title, &place.marks)
            } else {
                vec![]
            };
            row()
                .id(("suggestion", n))
                .role(Role::ListBoxOption)
                .aria_selected(on)
                .aria_label(title.clone())
                .h(px(26.))
                .px(px(8.))
                .gap(px(7.))
                .rounded(theme::round(6.))
                .text_size(px(12.))
                .text_color(if on { t.chosen } else { t.ink })
                .when(on, |d| d.bg(t.selection))
                .when(!on, |d| d.hover(move |s| s.bg(hover)))
                .child(symbol_in(
                    16.,
                    if e.gone.is_some() {
                        "arrow.turn.down.right"
                    } else if recent && visited {
                        "clock"
                    } else {
                        "folder"
                    },
                    11.,
                    if on { t.chosen } else { t.accent },
                ))
                .child(div().max_w(px(260.)).truncate().flex_shrink_0().child(
                    StyledText::new(title).with_highlights(marks.into_iter().map(|r| (r, style))),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis_start()
                        .text_size(px(11.))
                        .text_color(if on { t.chosen_soft } else { t.soft })
                        .child(parent),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.dismiss(w, cx);
                        app.go(to.clone(), cx)
                    }),
                )
        });
        let list = col()
            .id("suggestions")
            .role(Role::ListBox)
            .aria_label(tr("Folders"))
            .occlude()
            .w(px(400.))
            .p(px(4.))
            .rounded(theme::round(10.))
            .bg(t.panel)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .children(head)
            .children(rows);
        Some(
            div()
                .absolute()
                .left_0()
                .when_else(above, |d| d.bottom(px(26.)), |d| d.top(px(26.)))
                .child(deferred(list)),
        )
    }
    /// The folder the path, pasting and new items mean: in columns that is
    /// the one folder that is chosen.
    pub fn target(&self, i: usize) -> PathBuf {
        let p = &self.panes[i];
        let one = p.selected.iter().next().filter(|_| p.selected.len() == 1);
        match (one, &p.after) {
            (Some(one), Some(level)) if level.path == *one => one.clone(),
            (Some(one), _) if p.searching() => {
                if p.chosen().next().is_some_and(|e| e.is_folder()) {
                    one.clone()
                } else {
                    one.parent().unwrap_or(p.path()).to_owned()
                }
            }
            _ => p.path().to_owned(),
        }
    }
}
/// How much is chosen. Folders that nobody measured are named, or a sum of
/// the files alone would pass for all of it.
fn chosen_size(picked: &browser::Picked, chosen: usize) -> Option<String> {
    let left_out = picked.unmeasured;
    if left_out >= chosen {
        return None;
    }
    let size = platform::size_text(Some(picked.bytes), picked.estimated);
    Some(match left_out {
        0 => size.to_string(),
        1 => trf("%@ + 1 folder", &[&size]),
        n => trf("%1$@ + %2$d folders", &[&size, &n]),
    })
}
/// What a slider looks like: the way, how much of it is used, and the thumb.
fn track(part: f32, width: f32, focused: bool) -> [Div; 3] {
    let t = look();
    let way = || div().h(px(3.)).rounded_full();
    [
        way().w_full().bg(t.pressed),
        way()
            .absolute()
            .left_0()
            .top(px(8.5))
            .w(px(6. + part * (width - 12.)))
            .bg(t.accent),
        div()
            .absolute()
            .left(px(part * (width - 12.)))
            .top(px(4.))
            .size(px(12.))
            .rounded_full()
            .bg(rgb(0xFFFFFF))
            .shadow_sm()
            .when_else(
                focused,
                |d| d.border_2().border_color(t.accent),
                |d| d.border_1().border_color(t.line),
            ),
    ]
}
/// Converts a window-space pointer X into a normalized `0.0..=1.0` position
/// along a slider whose 12 px thumb travels inside `track`.
pub fn slider_part(x: Pixels, track: Bounds<Pixels>) -> f32 {
    let thumb = px(12.);
    let usable = track.size.width - thumb;
    if usable > px(0.) {
        ((x - (track.left() + thumb / 2.)) / usable).clamp(0., 1.)
    } else if track.size.width > px(0.) {
        ((x - track.left()) / track.size.width).clamp(0., 1.)
    } else {
        0.
    }
}
pub fn text_width(text: &str, size: f32, weight: FontWeight, t: &Look, w: &Window) -> f32 {
    use std::cell::RefCell;
    type Entry = (u32, u32, &'static str, f32);
    thread_local! {
        static WIDTHS: RefCell<HashMap<String, smallvec::SmallVec<[Entry; 4]>>> = RefCell::default();
    }
    let key = (size.to_bits(), weight.0.to_bits(), t.theme.details);
    if let Some(width) = WIDTHS.with_borrow(|all| {
        all.get(text)
            .and_then(|list| list.iter().find(|e| (e.0, e.1, e.2) == key).map(|e| e.3))
    }) {
        return width;
    }
    let face = Font { weight, ..font(t.theme.details) };
    let width = measure_text(text, size, face, t.ink, w);
    WIDTHS.with_borrow_mut(|all| {
        if all.len() >= 1024 {
            all.clear();
        }
        all.entry(text.to_owned())
            .or_default()
            .push((key.0, key.1, key.2, width));
    });
    width
}

pub fn measure_text(text: &str, size: f32, face: Font, ink: Rgba, w: &Window) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: face,
        color: ink.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = SharedString::from(text.replace('\n', " "));
    f32::from(w.text_system().shape_line(shaped, px(size), &[run], None).width).ceil()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn path_shape_keeps_themes_position_and_controls() {
        for (id, theme) in theme::all().enumerate() {
            for pill in [false, true] {
                let look = theme::get(
                    id,
                    false,
                    theme::Touches {
                        pill_path: Some(pill),
                        ..Default::default()
                    },
                );
                let b = look.path_bar();
                assert_eq!(b.top, theme.bar.top);
                assert_eq!(b.corner == b.height / 2., pill, "{}", theme.name);
                if pill {
                    assert!(b.margin > 0. && b.height >= 32. && !b.line);
                }
            }
        }
    }
    #[::core::prelude::v1::test]
    fn a_sum_says_which_folders_it_leaves_out() {
        let of = |unmeasured| {
            let mut picked = browser::Picked::default();
            (picked.bytes, picked.unmeasured) = (47, unmeasured);
            picked
        };
        assert!(!chosen_size(&of(0), 3).unwrap().contains('+'));
        assert!(chosen_size(&of(1), 3).unwrap().contains("+ 1"));
        assert!(chosen_size(&of(2), 3).unwrap().contains("+ 2"));
        // Nothing but folders: there is no sum to speak of.
        assert_eq!(chosen_size(&of(3), 3), None);
    }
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
    #[::core::prelude::v1::test]
    fn slider_position_aligns_with_thumb_centers_and_clamps() {
        let track = Bounds::new(point(px(100.), px(20.)), size(px(130.), px(20.)));
        assert_eq!(slider_part(px(80.), track), 0.);
        assert_eq!(slider_part(px(106.), track), 0.);
        assert!((slider_part(px(165.), track) - 0.5).abs() < 1e-4);
        assert_eq!(slider_part(px(224.), track), 1.);
        assert_eq!(slider_part(px(260.), track), 1.);
    }
}
