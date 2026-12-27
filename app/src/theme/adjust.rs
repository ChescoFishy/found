//! What can be changed about every theme, one line for each. It shows what is
//! in force, the theme's own choice included.
use super::{custom::ColorField, *};
use view::{Slider, row};

type Undo = fn(&mut Touches);

impl Browser {
    fn values<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        all: &'static [(&'static str, T)],
        now: fn(&Look) -> T,
        field: fn(&mut Touches) -> &mut Option<T>,
        cx: &mut Cx,
    ) -> Highlight {
        let choices = move |app: &Browser| {
            let on = now(&app.chosen_look());
            let one = |&(title, value): &(&'static str, T)| {
                settings::choice(tr(title), value == on, move |app, _, cx| {
                    app.touch(cx, |o| *field(o) = Some(value))
                })
            };
            all.iter().map(one).collect()
        };
        settings::menu_button(id, choices, self, cx)
    }
    fn level(&self, kind: Slider, label: &str, level: u8, cx: &mut Cx) -> Div {
        let text = if level == 0 && kind == Slider::Gradient {
            tr("Off")
        } else {
            format!("{}%", u32::from(level) * 100 / u32::from(STEPS))
        };
        let text = div().text_size(px(11.)).text_color(look().soft).child(text);
        row()
            .gap(px(8.))
            .child(text)
            .child(self.level_slider(kind, tr(label), level, 130., cx))
    }
    fn colors(&self, title: &'static str, field: ColorField, cx: &mut Cx) -> Div {
        let t = look();
        let current = *field(&mut self.settings.touches.clone());
        let dots = SWATCHES.map(|color| {
            let label = format!("#{color:06X}");
            let on = current == Some(color);
            row()
                .id((title, color as usize))
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .tooltip(view::tip(label))
                .size(px(18.))
                .rounded_full()
                .bg(rgb(color))
                .justify_center()
                .border_1()
                .border_color(t.line)
                .when(on, |d| {
                    d.child(view::symbol("checkmark", 9., foreground(rgb(color))))
                })
                .on_click(
                    cx.listener(move |app, _, _, cx| app.touch(cx, |o| *field(o) = Some(color))),
                )
        });
        let other = current.filter(|c| !SWATCHES.contains(c));
        let custom = row()
            .id(title)
            .role(Role::Button)
            .aria_label(tr(title))
            .min_w(px(82.))
            .h(px(22.))
            .px(px(8.))
            .gap(px(5.))
            .justify_center()
            .rounded(round(6.))
            .text_size(px(12.))
            .when_some(other, |d, color| {
                d.child(div().size(px(10.)).rounded_full().bg(rgb(color)))
            })
            .child(other.map_or_else(|| tr("Custom…"), |c| format!("#{c:06X}")))
            .on_click(cx.listener(move |app, _, w, cx| {
                let now = current.map_or_else(|| "#".into(), |c| format!("#{c:06X}"));
                app.prompt(title, now, w, cx)
            }))
            .highlight(t.button, t.pressed, false);
        row().gap(px(7.)).children(dots).child(custom)
    }
    pub(super) fn theme_options(&self, cx: &mut Cx) -> settings::Form {
        const ROWS: &[(&str, Rows)] = &[
            ("Plain", Rows::Plain),
            ("Lines", Rows::Lines),
            ("Alternating", Rows::Alternating),
        ];
        const DIVIDERS: &[(&str, Dividers)] = &[
            ("Hidden", Dividers::Hidden),
            ("Soft", Dividers::Soft),
            ("Strong", Dividers::Strong),
        ];
        const TABS: &[(&str, TabStyle)] = &[
            ("Round", TabStyle::Capsule),
            ("Flat", TabStyle::Flat),
            ("Underlined", TabStyle::Underline),
        ];
        const TOOLS: &[(&str, ToolStyle)] = &[
            ("Filled", ToolStyle::Tray),
            ("Bare", ToolStyle::Bare),
            ("Outlined", ToolStyle::Outline),
        ];
        // The colors are those of the window, the values those of the theme.
        let ink = look().ink;
        let t = self.chosen_look();
        let o = self.settings.touches;
        let reset = |id: &'static str, changed: bool, undo: Undo, cx: &mut Cx| {
            changed.then(|| {
                settings::reset_button(id, tr("The theme’s own"), cx, move |app, _, cx| {
                    app.touch(cx, undo)
                })
            })
        };
        let mut form = settings::Form::resettable();
        for (index, (title, field)) in COLORS.into_iter().enumerate() {
            let changed = field(&mut o.clone()).is_some();
            let undo = changed.then(|| {
                settings::reset_button(
                    ("reset-color", index),
                    tr("The theme’s own"),
                    cx,
                    move |app, _, cx| app.touch(cx, |o| *field(o) = None),
                )
            });
            form = form
                .row(tr(title), self.colors(title, field, cx))
                .with_reset(undo);
        }
        let tabs = self.values("tab-style", TABS, |t| t.tabs, |o| &mut o.tabs, cx);
        let tools = self.values("tool-style", TOOLS, |t| t.tools, |o| &mut o.tools, cx);
        let rows = self.values("rows", ROWS, |t| t.rows, |o| &mut o.rows, cx);
        let dividers = self.values(
            "dividers",
            DIVIDERS,
            |t| t.dividers,
            |o| &mut o.dividers,
            cx,
        );
        let contrast = self.level(Slider::RowContrast, "Row contrast", t.row_contrast, cx);
        let gradient = self.level(Slider::Gradient, "Gradients", t.gradient, cx);
        let pill = t.pill_path;
        form.row(tr("Tabs"), tabs)
            .with_reset(reset("reset-tabs", o.tabs.is_some(), |o| o.tabs = None, cx))
            .row(tr("Toolbar"), tools)
            .with_reset(reset(
                "reset-tools",
                o.tools.is_some(),
                |o| o.tools = None,
                cx,
            ))
            .row(tr("Rows:"), rows)
            .with_reset(reset("reset-rows", o.rows.is_some(), |o| o.rows = None, cx))
            .when(t.rows != Rows::Plain, |f| {
                f.row(tr("Row contrast:"), contrast).with_reset(reset(
                    "reset-contrast",
                    o.contrast.is_some(),
                    |o| o.contrast = None,
                    cx,
                ))
            })
            .row(tr("Dividers:"), dividers)
            .with_reset(reset(
                "reset-dividers",
                o.dividers.is_some(),
                |o| o.dividers = None,
                cx,
            ))
            .row(tr("Gradients:"), gradient)
            .with_reset(reset(
                "reset-gradient",
                o.gradient.is_some(),
                |o| o.gradient = None,
                cx,
            ))
            .toggle(
                "path-bar",
                tr("Show the bar with the path and status"),
                t.bar_shown,
                cx,
                |app, _, cx| app.touch(cx, |o| o.no_bar = !o.no_bar),
            )
            .with_reset(reset("reset-bar", o.no_bar, |o| o.no_bar = false, cx))
            .toggle(
                "pill-path",
                tr("Pill-shaped path bar"),
                pill,
                cx,
                move |app, _, cx| app.touch(cx, |o| o.pill_path = Some(!pill)),
            )
            .with_reset(reset(
                "reset-pill",
                o.pill_path.is_some(),
                |o| o.pill_path = None,
                cx,
            ))
            .note(
                row()
                    .min_h(px(30.))
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(tr("These stay as they are when you choose another theme.")),
                    )
                    .when(o != Touches::default(), |d| {
                        d.child(
                            view::button(tr("Use Theme’s Own"), "Use Theme’s Own", cx)
                                .h(px(21.))
                                .text_color(ink),
                        )
                    }),
            )
    }
    /// Change something about the theme that is worn. What ends up as the theme
    /// has it anyway is no change.
    pub(super) fn touch(&mut self, cx: &mut Cx, change: impl FnOnce(&mut Touches)) {
        change(&mut self.settings.touches);
        self.settle_touches();
        self.save(cx);
        cx.notify()
    }
    pub fn settle_touches(&mut self) {
        let own =
            [false, true].map(|dark| get(self.settings.theme_in(dark), dark, Touches::default()));
        self.settings.touches.settle(&own)
    }
}
