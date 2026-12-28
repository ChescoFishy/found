//! Settings > Themes: whether Found is light or dark, what it wears then, and
//! every theme as a window in small.
use super::*;
use locale::trf;
use view::{col, row};

/// Tiles in a row of the settings window.
const ACROSS: usize = 4;
const WIDTH: f32 = 135.;
const TILE: Size<Pixels> = size(px(125.), px(80.));
/// The two at the top, one for the light and one for the dark.
const LARGE: Size<Pixels> = size(px(168.), px(108.));

/// What the page remembers while it is open.
#[derive(Default)]
pub struct Picker {
    adjusting: bool,
    /// Whether themes are chosen for the dark, once there is one for each.
    /// Until that is said it is what shows.
    dark: Option<bool>,
    /// The chosen tile has to scroll into view.
    reveal: Rc<Cell<bool>>,
    pub scroll: ScrollHandle,
}
/// A theme, or one of those that were saved.
#[derive(Clone)]
struct Tile {
    theme: usize,
    saved: Option<Preset>,
}
impl Tile {
    fn name(&self) -> SharedString {
        match &self.saved {
            Some(p) => p.name.clone().into(),
            None => theme_at(self.theme).name.into(),
        }
    }
}
fn theme_at(id: usize) -> &'static Theme {
    all().nth(id).unwrap_or(&FOUND)
}
/// Where an arrow key leads from a tile. Every group begins a row of its own,
/// and the last one is seldom full.
fn step(groups: &[usize], at: usize, key: &str) -> usize {
    let mut rows = vec![];
    let mut first = 0;
    for &count in groups {
        rows.extend(
            (0..count)
                .step_by(ACROSS)
                .map(|i| (first + i, ACROSS.min(count - i))),
        );
        first += count;
    }
    let last = first.saturating_sub(1);
    let line = rows.iter().rposition(|r| r.0 <= at).unwrap_or(0);
    let column = at - rows.get(line).map_or(at, |r| r.0);
    let on = |line: usize| rows.get(line).map_or(at, |r| r.0 + column.min(r.1 - 1));
    match key {
        "left" => at.saturating_sub(1),
        "right" => (at + 1).min(last),
        "up" if line > 0 => on(line - 1),
        "down" => on(line + 1),
        "home" => 0,
        "end" => last,
        _ => at,
    }
}

impl Browser {
    /// Whether what is chosen now is for the dark.
    pub(super) fn choosing_dark(&self) -> bool {
        let shown = look().dark;
        self.looks
            .dark
            .filter(|_| self.settings.night.is_some())
            .unwrap_or(shown)
    }
    /// The look the page is about, which need not be the one of the window.
    pub fn chosen_look(&self) -> Rc<Look> {
        let dark = self.choosing_dark();
        let id = self.settings.theme_in(dark);
        get_with_contrast(id, dark, look().contrast, self.settings.touches)
    }
    /// The saved theme that is worn as it was saved.
    pub(super) fn worn_preset(&self) -> Option<&Preset> {
        let now = (
            self.settings.theme_in(self.choosing_dark()),
            self.settings.touches,
        );
        self.settings
            .saved_themes
            .iter()
            .find(|p| (p.theme, p.touches) == now)
    }
    fn tiles(&self) -> Vec<(&'static str, Vec<Tile>)> {
        let saved = self.settings.saved_themes.iter().map(|p| Tile {
            theme: p.theme,
            saved: Some(p.clone()),
        });
        let mut all = vec![("Yours", saved.collect::<Vec<_>>())];
        all.extend(groups().map(|(group, themes)| {
            let plain = |(theme, _)| Tile { theme, saved: None };
            (group.title(), themes.into_iter().map(plain).collect())
        }));
        all.retain(|(_, tiles)| !tiles.is_empty());
        all
    }
    fn is_worn(&self, tile: &Tile) -> bool {
        match (&tile.saved, self.worn_preset()) {
            (Some(p), Some(worn)) => p.name == worn.name,
            (None, None) => tile.theme == self.settings.theme_in(self.choosing_dark()),
            _ => false,
        }
    }
    fn choose_tile(&mut self, tile: Tile, cx: &mut Cx) {
        if let Some(p) = tile.saved {
            return self.put_on(p, cx);
        }
        let dark = self.choosing_dark();
        self.set(cx, |s| s.wear(tile.theme, dark))
    }
    /// Wear a theme with its changes, and none of those made before.
    pub(super) fn put_on(&mut self, p: Preset, cx: &mut Cx) {
        let dark = self.choosing_dark();
        self.set(cx, |s| {
            s.set_theme(p.theme, dark);
            s.touches = p.touches
        })
    }
    /// The arrow keys go from tile to tile, and Tab from light to dark.
    pub fn picker_key(&mut self, k: &Keystroke, cx: &mut Cx) -> bool {
        if self.page != Some("Themes") || !self.panel.is_empty() || k.modifiers.modified() {
            return false;
        }
        let key = k.key.as_str();
        if key == "tab" && self.settings.night.is_some() {
            self.looks.dark = Some(!self.choosing_dark());
            cx.notify();
            return true;
        }
        if !matches!(key, "left" | "right" | "up" | "down" | "home" | "end") {
            return false;
        }
        let groups = self.tiles();
        let counts: Vec<_> = groups.iter().map(|g| g.1.len()).collect();
        let tiles: Vec<_> = groups.into_iter().flat_map(|g| g.1).collect();
        let at = tiles.iter().position(|t| self.is_worn(t)).unwrap_or(0);
        let to = step(&counts, at, key);
        if to != at {
            self.looks.reveal.set(true);
            self.choose_tile(tiles[to].clone(), cx)
        }
        true
    }
    /// Whether the sliders of the page are there to be reached with Tab.
    pub fn adjusts_theme(&self) -> bool {
        self.page == Some("Themes") && self.looks.adjusting
    }
    pub fn theme_picker(&mut self, cx: &mut Cx) -> Div {
        let folder = self.sample_folder(16., cx);
        let own_dark = self.settings.night.is_some();
        let appearance = Appearance::ALL.map(|(a, cmd, _)| (cmd, a == self.settings.appearance));
        let form = settings::Form::default()
            .row(tr("Appearance"), settings::words(appearance.into(), cx))
            .toggle(
                "night",
                tr("Use another theme in the dark"),
                own_dark,
                cx,
                |app, _, cx| {
                    app.looks.dark = app.settings.night.is_none().then_some(true);
                    app.set(cx, |s| s.night = s.night.xor(Some(s.theme)))
                },
            );
        col()
            .gap(px(18.))
            .child(form)
            .child(self.worn_theme(folder.as_ref(), cx))
            .when(self.looks.adjusting, |d| {
                d.child(arrive(
                    div().relative().child(self.theme_options(cx)),
                    "adjust",
                    point(0., -4.),
                    look().theme.quick,
                ))
            })
            .children(self.gallery(folder.as_ref(), cx))
    }
    /// What Found wears in the light and in the dark, and what that is called.
    fn worn_theme(&self, folder: Option<&platform::Picture>, cx: &mut Cx) -> Div {
        let t = look();
        let own_dark = self.settings.night.is_some();
        let choosing = self.choosing_dark();
        let touches = self.settings.touches;
        let samples = [(false, "Light"), (true, "Dark")].map(|(dark, title)| {
            let id = self.settings.theme_in(dark);
            let worn = get_with_contrast(id, dark, t.contrast, touches);
            let on = own_dark && choosing == dark;
            let ring = if on { t.accent } else { rgba(0) };
            let caption = if own_dark {
                format!("{}: {}", tr(title), worn.theme.name)
            } else {
                tr(title)
            };
            col()
                .id(title)
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .p(px(2.))
                        .rounded(round(10.))
                        .border_2()
                        .border_color(ring)
                        .child(sample::sample(&worn, folder, LARGE)),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(if on { t.ink } else { t.soft })
                        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(caption.clone()),
                )
                .when(own_dark, |d| {
                    d.role(Role::RadioButton)
                        .aria_label(caption)
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.looks.dark = Some(dark);
                            cx.notify()
                        }))
                })
        });
        let theme = theme_at(self.settings.theme_in(choosing));
        let preset = self.worn_preset();
        let (name, idea) = match preset {
            Some(p) => (p.name.clone(), trf("Made from %@", &[&theme.name])),
            None => (theme.name.to_owned(), tr(theme.idea)),
        };
        let changes = touches.count();
        let changed = match changes {
            _ if preset.is_some() => None,
            0 => None,
            1 => Some(tr("1 change of yours")),
            n => Some(trf("%d changes of yours", &[&n])),
        };
        let more = row()
            .id("theme-more")
            .role(Role::Button)
            .aria_label(tr("More"))
            .size(px(24.))
            .justify_center()
            .rounded(round(6.))
            .child(view::symbol("ellipsis", 12., t.ink))
            .on_click(cx.listener(|app, _, w, cx| app.theme_menu(w, cx)))
            .highlight(t.button, t.pressed, false);
        row().items_start().gap(px(8.)).children(samples).child(
            col()
                .flex_1()
                .min_w_0()
                .min_h(LARGE.height + px(8.))
                .py(px(4.))
                .pl(px(8.))
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .truncate()
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(t.soft)
                        .flex_shrink_0()
                        .child(idea),
                )
                .children(changed.map(|text| {
                    div()
                        .text_size(px(12.))
                        .text_color(t.accent_text)
                        .child(text)
                }))
                .child(div().flex_1())
                .child(
                    row()
                        .gap(px(6.))
                        .child(view::button(
                            if self.looks.adjusting {
                                tr("Done")
                            } else {
                                tr("Adjust")
                            },
                            "Adjust Theme",
                            cx,
                        ))
                        .when(changes > 0 && preset.is_none(), |d| {
                            d.child(view::button(tr("Save…"), "Save Theme", cx))
                        })
                        .child(more),
                ),
        )
    }
    /// What can be done with the theme that is worn.
    fn theme_menu(&mut self, w: &mut Window, cx: &mut Cx) {
        let touched = self.settings.touches != Touches::default();
        let preset = self.worn_preset().cloned();
        let mut menu = context::Choices::default();
        menu.line(
            tr("Save Theme…"),
            touched && preset.is_none(),
            None,
            None,
            |app, w, cx| app.run("Save Theme", w, cx),
        )
        .line(
            tr("Use Theme’s Own"),
            touched,
            None,
            None,
            |app, w, cx| app.run("Use Theme’s Own", w, cx),
        )
        .rule()
        .add(tr("Copy as Text"), |app, _, cx| app.copy_theme(None, cx))
        .add(tr("Paste Theme"), |app, _, cx| app.paste_theme(cx));
        if let Some(p) = preset {
            menu.rule().add(tr("Remove…"), move |app, w, cx| {
                app.ask_to_remove(p.name, w, cx)
            });
        }
        menu.open(w, cx)
    }
    /// Every theme there is, in groups.
    fn gallery(&self, folder: Option<&platform::Picture>, cx: &mut Cx) -> Vec<AnyElement> {
        let t = look();
        let dark = self.choosing_dark();
        let touches = self.settings.touches;
        let worn_preset = self.worn_preset().is_some();
        let groups = self.tiles().into_iter().map(|(title, tiles)| {
            let shown = tiles.into_iter().map(|tile| {
                let on = self.is_worn(&tile);
                // What was changed goes on to the next theme, unless it was
                // saved: then it stays behind.
                let touches = match &tile.saved {
                    Some(p) => p.touches,
                    None if worn_preset => Touches::default(),
                    None => touches,
                };
                let drawn = get_with_contrast(tile.theme, dark, t.contrast, touches);
                self.tile(tile, &drawn, on, folder, cx)
            });
            col()
                .id(title)
                .role(Role::RadioGroup)
                .aria_label(tr(title))
                .gap(px(8.))
                .child(
                    div()
                        .px(px(5.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.soft)
                        .child(tr(title)),
                )
                .child(row().items_start().flex_wrap().gap(px(9.)).children(shown))
                .into_any_element()
        });
        groups.collect()
    }
    fn tile(
        &self,
        tile: Tile,
        drawn: &Look,
        on: bool,
        folder: Option<&platform::Picture>,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let t = look();
        let name = tile.name();
        let idea = match &tile.saved {
            Some(_) => trf("Made from %@", &[&theme_at(tile.theme).name]),
            None => tr(theme_at(tile.theme).idea),
        };
        let edge = part(t.ink, 0.2);
        let saved = tile.saved.clone();
        col()
            .id(SharedString::from(format!(
                "theme {name} {}",
                saved.is_some()
            )))
            .role(Role::RadioButton)
            .aria_label(name.clone())
            .aria_description(idea.clone())
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .group("theme")
            .relative()
            .w(px(WIDTH))
            .gap(px(4.))
            .items_center()
            // What is said about the one that is on is above.
            .when(!on, |d| d.tooltip(view::tip(idea)))
            .child(
                div()
                    .p(px(2.))
                    .rounded(px(10.))
                    .border_2()
                    .border_color(if on { t.accent } else { rgba(0) })
                    .when(!on, |d| d.group_hover("theme", |s| s.border_color(edge)))
                    .child(sample::sample(drawn, folder, TILE)),
            )
            .child(
                row()
                    .max_w_full()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .when(on, |d| {
                        d.font_weight(FontWeight::SEMIBOLD).child(view::symbol(
                            "checkmark",
                            9.,
                            t.accent_text,
                        ))
                    })
                    .child(div().min_w_0().truncate().child(name)),
            )
            .when(on, |d| d.child(self.reveal_tile()))
            .on_click(cx.listener(move |app, _, _, cx| app.choose_tile(tile.clone(), cx)))
            .when_some(saved, |d, p| {
                d.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_, _, w, cx| {
                        cx.stop_propagation();
                        let (copied, removed) = (p.clone(), p.name.clone());
                        let mut menu = context::Choices::default();
                        menu.add(tr("Copy as Text"), |app, _, cx| {
                            app.copy_theme(Some(copied), cx)
                        })
                        .rule()
                        .add(tr("Remove…"), |app, w, cx| {
                            app.ask_to_remove(removed, w, cx)
                        });
                        menu.open(w, cx)
                    }),
                )
            })
    }
    /// Lies over the chosen tile and brings it into view when it was chosen
    /// with a key.
    fn reveal_tile(&self) -> impl IntoElement {
        const SPACE: Pixels = px(16.);
        let (reveal, scroll) = (self.looks.reveal.clone(), self.looks.scroll.clone());
        let look_after = move |b: Bounds<Pixels>, w: &mut Window, cx: &mut App| {
            if !reveal.take() {
                return;
            }
            let room = scroll.bounds();
            let above = room.top() + SPACE - b.top();
            let below = b.bottom() + SPACE - room.bottom();
            let by = if above > px(0.) {
                above
            } else if below > px(0.) {
                -below
            } else {
                return;
            };
            let at = scroll.offset();
            scroll.set_offset(point(at.x, (at.y + by).min(px(0.))));
            w.defer(cx, |w, _| w.refresh())
        };
        canvas(look_after, |_, _, _, _| {}).absolute().size_full()
    }
    /// Choose a theme or an appearance by name. Whether it was one.
    pub fn theme_command(&mut self, cmd: &str, cx: &mut Cx) -> bool {
        if let Some(id) = index(cmd) {
            self.set(cx, |s| s.wear(id, look().dark))
        } else if let Some(appearance) = Appearance::named(cmd) {
            self.set(cx, |s| s.appearance = appearance)
        } else if cmd == "Adjust Theme" && self.page == Some("Themes") {
            self.looks.adjusting ^= true;
            self.active_slider = None;
            cx.notify()
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn arrow_keys_go_through_groups_as_they_are_drawn() {
        // 0 1 2 | 3 4 5 6 / 7 8 | 9
        let go = |at, key| step(&[3, 6, 1], at, key);
        assert_eq!((go(0, "left"), go(9, "right")), (0, 9));
        assert_eq!((go(2, "right"), go(3, "left")), (3, 2));
        assert_eq!((go(1, "down"), go(4, "down"), go(6, "down")), (4, 8, 8));
        assert_eq!((go(8, "down"), go(9, "down")), (9, 9));
        assert_eq!(
            (go(9, "up"), go(8, "up"), go(6, "up"), go(1, "up")),
            (7, 4, 2, 1)
        );
        assert_eq!((go(5, "home"), go(5, "end")), (0, 9));
        // Down and right reach every theme there is.
        let groups: Vec<_> = groups().map(|g| g.1.len()).collect();
        let mut at = 0;
        for i in 0..all().count() {
            assert_eq!(at, i);
            at = step(&groups, at, "right");
        }
    }
}
