//! Named snapshots of a base theme and its overrides.
use super::*;
use serde::{Deserialize, Serialize};
use view::row;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub theme: usize,
    pub touches: Touches,
}

pub type ColorField = fn(&mut Touches) -> &mut Option<u32>;
pub const COLORS: [(&str, ColorField); 3] = [
    ("Accent color", |o| &mut o.accent),
    ("Selection color", |o| &mut o.selection),
    ("Sidebar tint", |o| &mut o.sidebar_tint),
];

/// The colors at hand, for each of them.
pub const SWATCHES: [u32; 8] = [
    0x1474df, 0x7254cf, 0xc23876, 0xd14b3a, 0xe89421, 0x20895b, 0x098993, 0x636976,
];

fn hex(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('#').unwrap_or(text);
    (digits.len() == 6 && digits.bytes().all(|c| c.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
}

impl Browser {
    pub(super) fn custom_themes(&self, cx: &mut Cx) -> settings::Form {
        let t = look();
        let mut form = settings::Form::default().section(tr("Custom themes"));
        let mut options = self.settings.touches;
        for (index, (title, field)) in COLORS.into_iter().enumerate() {
            let current = *field(&mut options);
            let mut controls = row().gap(px(6.));
            for color in SWATCHES {
                let label = format!("#{color:06X}");
                let on = current == Some(color);
                controls = controls.child(
                    row()
                        .id((title, color as usize))
                        .role(Role::RadioButton)
                        .aria_label(label.clone())
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .tooltip(view::tip(label))
                        .size(px(20.))
                        .rounded_full()
                        .bg(rgb(color))
                        .justify_center()
                        .border_1()
                        .border_color(t.line)
                        .when(on, |d| {
                            d.child(view::symbol("checkmark", 10., foreground(rgb(color))))
                        })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.touch(cx, |o| *field(o) = Some(color))
                        })),
                );
            }
            let label = current.map_or_else(|| tr("Custom…"), |c| format!("#{c:06X}"));
            controls = controls.child(
                row()
                    .id(title)
                    .role(Role::Button)
                    .aria_label(tr(title))
                    .min_w(px(82.))
                    .h(px(22.))
                    .px(px(8.))
                    .justify_center()
                    .rounded(round(6.))
                    .text_size(px(12.))
                    .child(label)
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.prompt(
                            title,
                            current.map_or_else(|| "#".into(), |c| format!("#{c:06X}")),
                            w,
                            cx,
                        )
                    }))
                    .highlight(t.button, t.pressed, false),
            );
            form = form.row(tr(title), controls).with_reset(current.map(|_| {
                settings::reset_button(
                    ("reset-color", index),
                    tr("Reset to default"),
                    cx,
                    move |app, _, cx| app.touch(cx, |o| *field(o) = None),
                )
            }));
        }
        form = form.row(
            tr("Current theme"),
            row().gap(px(8.)).child(t.theme.name).child(view::button(
                tr("Save Theme…"),
                "Save Theme",
                cx,
            )),
        );
        for (index, preset) in self.settings.saved_themes.iter().enumerate() {
            let active =
                preset.theme == self.settings.theme && preset.touches == self.settings.touches;
            let (theme, touches) = (preset.theme, preset.touches);
            let name = preset.name.clone();
            let apply = row()
                .id(("apply-theme", index))
                .role(Role::Button)
                .aria_label(name.clone())
                .h(px(22.))
                .px(px(10.))
                .rounded(round(6.))
                .child(if active { tr("In use") } else { tr("Apply") })
                .on_click(cx.listener(move |app, _, _, cx| {
                    if app.settings.theme != theme || app.settings.touches != touches {
                        app.settings.theme = theme;
                        app.touch(cx, |o| *o = touches);
                    }
                }))
                .highlight(if active { t.pressed } else { t.button }, t.pressed, active);
            let remove = row()
                .id(("remove-theme", index))
                .role(Role::Button)
                .aria_label(tr("Remove"))
                .size(px(22.))
                .justify_center()
                .rounded(round(6.))
                .child(view::symbol("trash", 12., t.soft))
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.panel = "Remove theme";
                    app.input.update(cx, |input, _| input.fill(name.clone()));
                    w.focus(&app.focus, cx);
                    cx.notify()
                }))
                .highlight(rgba(0), t.pressed, false);
            form = form.row(
                preset.name.clone(),
                row().gap(px(8.)).child(apply).child(remove),
            );
        }
        form
    }

    pub fn theme_prompt_open(&self) -> bool {
        self.page == Some("Themes")
            && (matches!(self.panel, "Save Theme" | "Remove theme")
                || COLORS.iter().any(|(title, _)| *title == self.panel))
    }

    fn theme_error(&self, text: &str) -> Option<String> {
        match self.panel {
            "Remove theme" => None,
            "Save Theme" if text.is_empty() || text.chars().count() > 40 => {
                Some(tr("Enter a name of up to 40 characters."))
            }
            "Save Theme"
                if self
                    .settings
                    .saved_themes
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case(text)) =>
            {
                Some(tr("That name is already in use."))
            }
            "Save Theme" => None,
            _ if hex(text).is_none() => Some(tr("Enter six hexadecimal digits, such as #1474DF.")),
            _ => None,
        }
    }

    pub fn theme_dialog(&self, cx: &mut Cx) -> Div {
        let text = self.input.read(cx).content.trim().to_owned();
        let error = self.theme_error(&text);
        let remove = self.panel == "Remove theme";
        let label = if remove {
            tr("Remove")
        } else if self.panel == "Save Theme" {
            tr("Save")
        } else {
            tr("Apply")
        };
        let mut sheet = dialog::sheet(390.).child(dialog::heading(tr(self.panel)));
        if remove {
            sheet = sheet.child(locale::trf("Remove “%@” from your saved themes?", &[&text]));
        } else {
            sheet = sheet.child(
                row()
                    .gap(px(8.))
                    .child(view::field(&self.input).flex_1().min_w_0().h(px(25.)))
                    .when_some(
                        hex(&text).filter(|_| self.panel != "Save Theme"),
                        |d, color| {
                            d.child(
                                div()
                                    .size(px(20.))
                                    .rounded_full()
                                    .border_1()
                                    .border_color(look().line)
                                    .bg(rgb(color)),
                            )
                        },
                    ),
            );
        }
        sheet
            .when_some(error.clone(), |d, msg| {
                d.child(div().text_size(px(12.)).text_color(look().soft).child(msg))
            })
            .child(
                row()
                    .justify_end()
                    .gap(px(8.))
                    .child(view::button(tr("Cancel"), "Dismiss", cx))
                    .child(if error.is_some() {
                        view::disabled_button(label, "Apply Theme Edit")
                    } else {
                        view::main_button(label, "Apply Theme Edit", cx)
                    }),
            )
    }

    pub fn accept_theme(&mut self, w: &mut Window, cx: &mut Cx) {
        let text = self.input.read(cx).content.trim().to_owned();
        if self.theme_error(&text).is_some() {
            return;
        }
        match self.panel {
            "Save Theme" => self.settings.saved_themes.push(Preset {
                name: text,
                theme: self.settings.theme,
                touches: self.settings.touches,
            }),
            "Remove theme" => self.settings.saved_themes.retain(|p| p.name != text),
            _ => {
                let Some((_, field)) = COLORS.iter().find(|(title, _)| *title == self.panel) else {
                    return;
                };
                *field(&mut self.settings.touches) = hex(&text);
            }
        }
        self.save(cx);
        self.dismiss(w, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn colors_are_exact_rgb_values() {
        assert_eq!(hex("#00aBcD"), Some(0xabcd));
        assert_eq!(hex("FFFFFF"), Some(0xffffff));
        for bad in ["#fff", "12345678", "+00000", "ZZZZZZ", "😀ab"] {
            assert_eq!(hex(bad), None);
        }
    }

    #[::core::prelude::v1::test]
    fn saved_themes_are_independent_and_survive_reload() {
        let mut settings = Settings::default();
        settings.touches.accent = Some(0x2d4971);
        settings.touches.pill_path = Some(false);
        settings.saved_themes.push(Preset {
            name: "  Ink  ".into(),
            theme: 3,
            touches: settings.touches,
        });
        settings.touches = Touches::default();
        let mut read: Settings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        read.normalize();
        assert_eq!(read.saved_themes.len(), 1);
        assert_eq!(read.saved_themes[0].name, "Ink");
        assert_eq!(read.saved_themes[0].theme, 3);
        assert_eq!(
            read.saved_themes[0].touches,
            settings.saved_themes[0].touches
        );
        assert_eq!(read.touches, Touches::default());
    }

    #[::core::prelude::v1::test]
    fn custom_selections_are_readable_in_both_appearances() {
        for (id, _) in all().enumerate() {
            for dark in [false, true] {
                for color in [0x000000, 0xffffff, 0x757575, 0xfbc914] {
                    let t = resolve(
                        id,
                        dark,
                        false,
                        Touches {
                            accent: Some(color),
                            selection: Some(color),
                            sidebar_tint: Some(color),
                            gradient: Some(STEPS),
                            ..Default::default()
                        },
                    );
                    assert_eq!(t.selection, rgb(color));
                    assert_eq!(t.side_selection, rgb(color));
                    assert!(contrast(t.chosen, t.selection) >= 4.5);
                    assert!(contrast(t.side_chosen, t.side_selection) >= 4.5);
                    assert!(contrast(t.on_accent, t.accent) >= 4.5);
                    assert!(contrast(t.side_mark, t.side_selection) >= 3.);
                    let window = over(t.window, if dark { rgb(0xffffff) } else { rgb(0) });
                    let list = over(t.list, window);
                    assert!(contrast(t.mark, list) >= 3., "{}", t.theme.name);
                    for bg in [t.sidebar, t.side_top].map(|c| over(c, window)) {
                        assert!(
                            contrast(over(t.side_ink, bg), bg) >= 4.5,
                            "{}",
                            t.theme.name
                        );
                    }
                }
            }
        }
    }
}
