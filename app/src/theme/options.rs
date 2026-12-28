//! What can be set about any theme: the strip with the path, how rows are told
//! apart, the lines between parts, and gradients. Until one of these is
//! touched the theme decides.
use super::*;

/// The sliders have this many steps, so few looks are ever worked out.
pub const STEPS: u8 = 10;
/// From how far along a slider is.
pub fn level_at(part: f32) -> u8 {
    (part.clamp(0., 1.) * f32::from(STEPS)).round() as u8
}
const USUAL: u8 = STEPS / 2;

/// How one row is told from the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rows {
    Plain,
    Lines,
    Alternating,
}
/// The lines between the parts of a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Dividers {
    Hidden,
    Soft,
    Strong,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Touches {
    pub no_bar: bool,
    pub pill_path: Option<bool>,
    pub accent: Option<u32>,
    pub selection: Option<u32>,
    pub sidebar_tint: Option<u32>,
    pub rows: Option<Rows>,
    pub contrast: Option<u8>,
    pub dividers: Option<Dividers>,
    pub gradient: Option<u8>,
    pub tabs: Option<TabStyle>,
    pub tools: Option<ToolStyle>,
}
impl Touches {
    /// How many things were changed.
    pub fn count(&self) -> usize {
        [
            self.no_bar,
            self.pill_path.is_some(),
            self.accent.is_some(),
            self.selection.is_some(),
            self.sidebar_tint.is_some(),
            self.rows.is_some(),
            self.contrast.is_some(),
            self.dividers.is_some(),
            self.gradient.is_some(),
            self.tabs.is_some(),
            self.tools.is_some(),
        ]
        .into_iter()
        .filter(|changed| *changed)
        .count()
    }
    /// Forget what is as all of these themes have it anyway.
    pub(super) fn settle(&mut self, own: &[Rc<Look>]) {
        fn same<T: PartialEq>(field: &mut Option<T>, own: &[Rc<Look>], of: fn(&Look) -> T) {
            if own.iter().all(|t| *field == Some(of(t))) {
                *field = None
            }
        }
        same(&mut self.pill_path, own, |t| t.pill_path);
        same(&mut self.rows, own, |t| t.rows);
        same(&mut self.contrast, own, |t| t.row_contrast);
        same(&mut self.dividers, own, |t| t.dividers);
        same(&mut self.gradient, own, |t| t.gradient);
        same(&mut self.tabs, own, |t| t.tabs);
        same(&mut self.tools, own, |t| t.tools);
    }
    pub fn normalize(&mut self) {
        for color in [
            &mut self.accent,
            &mut self.selection,
            &mut self.sidebar_tint,
        ] {
            *color = color.filter(|v| *v <= 0xffffff);
        }
        self.contrast = self.contrast.map(|c| c.min(STEPS));
        self.gradient = self.gradient.map(|g| g.min(STEPS));
    }
}
/// A color in the strength asked for; the middle is the color itself. Weaker
/// it fades, stronger it takes on more of the ink.
fn strength(color: Rgba, ink: Rgba, contrast: u8, most: f32) -> Rgba {
    let step = f32::from(contrast.min(STEPS)) / f32::from(USUAL);
    if step <= 1. {
        part(color, color.a * (0.25 + 0.75 * step))
    } else {
        layer(part(ink, (step - 1.) * most), color)
    }
}
/// One color on another, either of which can be translucent.
fn layer(top: Rgba, under: Rgba) -> Rgba {
    if top.a == 0. {
        return under;
    }
    let a = top.a + under.a * (1. - top.a);
    let mix = |x: f32, y: f32| (x * top.a + y * under.a * (1. - top.a)) / a;
    Rgba {
        r: mix(top.r, under.r),
        g: mix(top.g, under.g),
        b: mix(top.b, under.b),
        a,
    }
}
fn fall(top: Rgba, bottom: Rgba) -> Background {
    if top == bottom {
        return bottom.into();
    }
    linear_gradient(
        180.,
        linear_color_stop(top, 0.),
        linear_color_stop(bottom, 1.),
    )
}

impl Look {
    /// Work the options into the colors. Before contrast is balanced.
    pub(super) fn touch(&mut self, touches: Touches) {
        self.bar_shown = !touches.no_bar;
        self.pill_path = touches
            .pill_path
            .unwrap_or(self.theme.bar.corner >= self.theme.bar.height / 2.);
        if let Some(color) = touches.accent {
            self.accent = rgb(color);
            self.side_icon = self.accent;
            self.mark = self.accent;
            self.side_mark = self.accent;
        }
        if let Some(color) = touches.selection {
            self.selection = rgb(color);
            self.side_selection = self.selection;
            self.chosen = foreground(self.selection);
            self.chosen_soft = self.chosen;
            self.side_chosen = self.chosen;
        }
        if let Some(color) = touches.sidebar_tint {
            self.sidebar = layer(part(rgb(color), 0.18), self.sidebar);
        }
        let own = if self.theme.list.lines {
            Rows::Lines
        } else if self.stripe.is_some() {
            Rows::Alternating
        } else {
            Rows::Plain
        };
        self.rows = touches.rows.unwrap_or(own);
        self.row_contrast = touches.contrast.unwrap_or(USUAL);
        let stripe = self
            .stripe
            .unwrap_or(part(self.ink, if self.dark { 0.05 } else { 0.04 }));
        self.stripe = (self.rows == Rows::Alternating)
            .then(|| strength(stripe, self.ink, self.row_contrast, 0.09));
        let line = if self.theme.list.lines {
            self.line
        } else {
            part(self.ink, 0.11)
        };
        self.row_line =
            (self.rows == Rows::Lines).then(|| strength(line, self.ink, self.row_contrast, 0.4));
        self.dividers = touches.dividers.unwrap_or(Dividers::Soft);
        self.divider = match self.dividers {
            Dividers::Hidden => rgba(0),
            Dividers::Soft => self.line,
            Dividers::Strong => layer(part(self.ink, 0.28), self.line),
        };
        self.gradient = touches.gradient.unwrap_or(self.theme.chrome.gradient);
        let amount = f32::from(self.gradient) / f32::from(STEPS);
        // Found keeps the window neutral even with a colorful system accent.
        let color = if self.id == 0 && touches.accent.is_none() {
            rgb(0x808080)
        } else {
            self.accent
        };
        let tint = |most: f32| part(color, amount * most);
        // A strong gradient over a custom tint can cross from a light to a
        // dark surface. Keep both ends readable with the same foreground.
        let window = over(self.window, if self.dark { rgb(0xffffff) } else { rgb(0) });
        let ink = foreground(over(self.sidebar, window));
        self.side_top = (0..=10)
            .rev()
            .map(|step| layer(tint(0.26 * (step as f32 / 10.)), self.sidebar))
            .find(|&top| contrast(ink, over(top, window)) >= 4.5)
            .unwrap_or(self.sidebar);
        self.head_top = tint(0.2);
        self.bar_end = layer(tint(0.14), self.bar);
        let chosen_amount = amount * 0.3;
        self.chosen_fill = if chosen_amount == 0. {
            self.selection.into()
        } else if foreground(over(self.selection, self.list)) == rgb(0xFFFFFF) {
            fall(
                self.selection,
                layer(part(rgb(0), chosen_amount), self.selection),
            )
        } else {
            fall(
                layer(part(rgb(0xFFFFFF), chosen_amount), self.selection),
                self.selection,
            )
        };
    }
    fn amount(&self) -> f32 {
        f32::from(self.gradient) / f32::from(STEPS)
    }
    pub fn side_fill(&self) -> Background {
        fall(self.side_top, self.sidebar)
    }
    /// Over the window, so it holds for themes that let the desktop through.
    pub fn head_fill(&self) -> Background {
        fall(self.head_top, part(self.head_top, 0.))
    }
    pub fn bar_fill(&self) -> Background {
        let start = if self.bar.a == 0. && self.bar_end.a > 0. {
            part(self.bar_end, 0.)
        } else {
            self.bar
        };
        fall(start, self.bar_end)
    }
    /// Over the bar of the one of two panes that has the keyboard. It has to be
    /// seen from the corner of an eye, which takes more in the dark.
    pub fn active_tint(&self) -> Rgba {
        part(self.accent, if self.dark { 0.22 } else { 0.14 })
    }
    /// The quiet text there.
    pub fn active_soft(&self) -> Rgba {
        // The desktop may shine through at its worst.
        let behind = if self.dark { rgb(0xFFFFFF) } else { rgb(0) };
        let window = over(self.window, behind);
        let on = |c: Rgba| over(self.active_tint(), over(c, window));
        readable(self.soft, &[on(self.bar), on(self.bar_end)], 4.5)
    }
    /// Shades away from the text on it, which is as readable as on the color.
    pub fn chosen_fill(&self) -> Background {
        self.chosen_fill
    }
    /// What toolbar buttons stand on.
    pub fn tool_fill(&self) -> Background {
        let light = part(
            rgb(0xFFFFFF),
            self.amount() * if self.dark { 0.12 } else { 0.5 },
        );
        fall(layer(light, self.tool), self.tool)
    }
}
/// Corners between controls and panels. Themes that keep to macOS have one
/// set of them for everything. Those with flat tabs are as square in panels as
/// in their toolbar, and the others are as they were drawn.
pub fn round(corner: f32) -> Pixels {
    let t = look();
    let theme = t.theme;
    px(if !theme.modern && t.tabs != TabStyle::Capsule {
        corner * (theme.chrome.corner / 8.).min(1.)
    } else if !theme.modern {
        corner
    } else if corner <= 5. {
        6.
    } else if corner < 10. {
        8.
    } else if corner < 14. {
        12.
    } else {
        18.
    })
}
/// The ends of buttons and chips: round, or as square as the toolbar.
pub fn pill() -> Pixels {
    let t = look();
    px(if t.tabs == TabStyle::Capsule {
        9999.
    } else {
        t.theme.chrome.corner
    })
}
/// A thin edge and a soft shadow, as macOS gives the groups of its toolbars.
pub fn raised<T: Styled>(plate: T) -> T {
    let t = look();
    if t.theme.chrome.glass_tools && t.dark {
        // A narrow outer rim and light reflected along the top and bottom.
        let rim = BoxShadow::new(px(0.), px(0.), rgba(0x000000_66).into()).spread_radius(px(0.5));
        let light = |y| {
            BoxShadow::new(px(0.), px(y), rgba(0xFFFFFF_18).into())
                .blur_radius(px(2.5))
                .inset()
        };
        return plate
            .border_1()
            .border_color(rgba(0xFFFFFF_1D))
            .shadow(vec![rim, light(1.), light(-1.)]);
    }
    let edge = if t.dark {
        rgba(0xFFFFFF_1A)
    } else {
        rgba(0x000000_12)
    };
    plate.border_1().border_color(edge).shadow_sm()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn with(id: usize, change: impl FnOnce(&mut Touches)) -> Look {
        let mut touches = Touches::default();
        change(&mut touches);
        resolve(id, false, false, touches)
    }
    #[::core::prelude::v1::test]
    fn untouched_themes_keep_their_own_rows_and_stay_flat() {
        for (id, theme) in all().enumerate().filter(|(_, t)| !t.modern) {
            let look = with(id, |_| {});
            let c = &theme.colors[0];
            assert_eq!(look.stripe, (c.stripe != 0).then(|| rgba(c.stripe)));
            assert_eq!(look.row_line.is_some(), theme.list.lines, "{}", theme.name);
            assert_eq!(look.divider, rgba(c.line));
            assert_eq!(look.side_fill(), look.sidebar.into());
            assert_eq!(look.chosen_fill(), look.selection.into());
            assert_eq!(look.bar_fill(), look.bar.into());
            assert!(look.bar_shown);
        }
    }
    #[::core::prelude::v1::test]
    fn found_and_lumen_share_defaults_but_keep_distinct_palettes() {
        assert_eq!(index("Found"), Some(0));
        let lumen_id = index("Lumen").unwrap();
        assert_eq!(
            listed().take(2).map(|(id, _)| id).collect::<Vec<_>>(),
            [0, lumen_id]
        );
        for dark in [false, true] {
            let found = resolve(0, dark, false, Touches::default());
            let lumen = resolve(lumen_id, dark, false, Touches::default());
            for t in [&found, &lumen] {
                assert!(t.theme.modern && t.theme.glass);
                assert_eq!(t.rows, Rows::Alternating);
                assert_eq!(t.gradient, 4);
                assert!(t.sidebar.a < 1.);
            }
            assert_ne!(found.sidebar, lumen.sidebar);
            assert_eq!(found.bar, if dark { rgb(0x282828) } else { rgb(0xF6F6F6) });
            for color in [
                found.tool,
                found.head_top,
                found.bar_end,
                found.stripe.unwrap(),
            ] {
                assert_eq!(color.r, color.g);
                assert_eq!(color.g, color.b);
            }
        }
    }
    #[::core::prelude::v1::test]
    fn rows_differ_more_the_further_the_slider_goes() {
        for (id, theme) in all().enumerate() {
            for rows in [Rows::Lines, Rows::Alternating] {
                let mut before = 0.;
                for step in 0..=STEPS {
                    let t = with(id, |o| (o.rows, o.contrast) = (Some(rows), Some(step)));
                    let list = over(t.list, over(t.window, rgb(0xFFFFFF)));
                    let mark = t.stripe.or(t.row_line).unwrap();
                    let now = contrast(over(mark, list), list);
                    assert!(now > before, "{} {rows:?} at {step}", theme.name);
                    before = now
                }
            }
        }
    }
    #[::core::prelude::v1::test]
    fn strong_dividers_stand_out_more_than_soft_ones() {
        for (id, theme) in all().enumerate() {
            let [soft, strong] = [Dividers::Soft, Dividers::Strong].map(|d| {
                let t = with(id, |o| o.dividers = Some(d));
                let list = over(t.list, over(t.window, rgb(0xFFFFFF)));
                contrast(over(t.divider, list), list)
            });
            assert!(strong > soft * 1.1, "{}: {soft} {strong}", theme.name);
        }
    }
    #[::core::prelude::v1::test]
    fn what_a_theme_has_anyway_is_no_change() {
        let own = Rc::new(with(0, |_| {}));
        let mut touches = Touches {
            rows: Some(own.rows),
            tabs: Some(own.tabs),
            gradient: Some(own.gradient + 1),
            accent: Some(0),
            ..Default::default()
        };
        assert_eq!(touches.count(), 4);
        touches.settle(std::slice::from_ref(&own));
        assert_eq!((touches.rows, touches.tabs), (None, None));
        assert_eq!(touches.count(), 2);
        // One of two themes would look different without it.
        let lined = Rc::new(with(0, |o| o.rows = Some(Rows::Lines)));
        touches.rows = Some(own.rows);
        touches.settle(&[own, lined]);
        assert_eq!(touches.count(), 3);
    }
    #[::core::prelude::v1::test]
    fn options_are_saved_and_kept_in_range() {
        let mut touches = Touches {
            contrast: Some(200),
            rows: Some(Rows::Lines),
            tabs: Some(TabStyle::Flat),
            tools: Some(ToolStyle::Outline),
            ..Default::default()
        };
        touches.normalize();
        assert_eq!(touches.contrast, Some(STEPS));
        let json = serde_json::to_string(&touches).unwrap();
        assert_eq!(serde_json::from_str::<Touches>(&json).unwrap(), touches);
        assert_eq!(
            serde_json::from_str::<Touches>("{}").unwrap(),
            Touches::default()
        );
    }
}
