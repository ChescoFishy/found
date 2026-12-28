//! The controls of settings, in rows with their names at the left. Each shows
//! what is true now, whoever changed it.
use super::*;
use gpui::prelude::FluentBuilder;
use view::{col, row, symbol};

type Set = Box<dyn FnOnce(&mut Browser, &mut Window, &mut Cx)>;
pub struct Choice {
    pub title: String,
    pub on: bool,
    pub set: Set,
}
pub fn choice(
    title: impl Into<String>,
    on: bool,
    set: impl FnOnce(&mut Browser, &mut Window, &mut Cx) + 'static,
) -> Choice {
    Choice {
        title: title.into(),
        on,
        set: Box::new(set),
    }
}
/// A switch of macOS. The row it is in takes the click and has the name.
#[derive(IntoElement)]
pub struct Switch(pub bool);
impl RenderOnce for Switch {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        let t = theme::look();
        let on = theme::distance("switch", f32::from(self.0), w);
        div()
            .relative()
            .w(px(34.))
            .h(px(18.))
            .rounded_full()
            .bg(if self.0 { t.accent } else { t.pressed })
            .border_1()
            .border_color(if self.0 { rgba(0) } else { t.faint })
            .child(
                div()
                    .absolute()
                    .top(px(1.))
                    .left(px(1. + 11. * on))
                    .w(px(19.))
                    .h(px(14.))
                    .rounded_full()
                    .bg(if self.0 {
                        t.switch_thumb()
                    } else {
                        rgb(0xFFFFFF)
                    })
                    .shadow_sm(),
            )
    }
}
/// Settings and View Options use the same grouped controls in every theme.
#[derive(Default, IntoElement)]
pub struct Form {
    rows: Vec<Part>,
    compact: bool,
    /// Every row keeps room for a button to reset it, so nothing moves aside.
    resettable: bool,
}
enum Part {
    Heading(AnyElement, Option<AnyElement>),
    Row(AnyElement, Option<AnyElement>),
    Pair(AnyElement),
    Note(AnyElement),
    Gap,
}
impl Form {
    pub fn compact() -> Self {
        Self {
            compact: true,
            ..Self::default()
        }
    }
    pub fn resettable() -> Self {
        Self {
            resettable: true,
            ..Self::compact()
        }
    }
    fn line(&self, label: impl Into<SharedString>, control: impl IntoElement) -> Div {
        let label: SharedString = label.into();
        let label = label.trim_end_matches(':').to_owned();
        row()
            .min_h(px(if self.compact { 27. } else { 36. }))
            .px(px(12.))
            .py(px(if self.compact { 2. } else { 6. }))
            .gap(px(12.))
            .child(div().flex_1().min_w_0().child(label))
            .child(div().flex_shrink_0().child(control))
    }
    pub fn row(mut self, label: impl Into<SharedString>, control: impl IntoElement) -> Self {
        self.rows.push(Part::Row(
            self.line(label, control).into_any_element(),
            None,
        ));
        self
    }
    /// A row that looks like nothing else here.
    pub fn item(mut self, item: impl IntoElement) -> Self {
        self.rows.push(Part::Row(item.into_any_element(), None));
        self
    }
    pub fn toggle(
        mut self,
        id: &'static str,
        title: String,
        on: bool,
        cx: &mut Cx,
        toggle: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
    ) -> Self {
        let line = self.line(title.clone(), Switch(on));
        let line = check_row(line, id, title, on, cx, toggle);
        self.rows.push(Part::Row(line.into_any_element(), None));
        self
    }
    /// Two controls of the same width, for short choices that belong together.
    /// Nothing separates one pair from the next.
    pub fn pair(mut self, left: AnyElement, right: AnyElement) -> Self {
        let half = |control| div().flex_1().min_w_0().child(control);
        let line = row()
            .min_h(px(if self.compact { 27. } else { 32. }))
            .px(px(12.))
            .gap(px(6.))
            .when(self.compact, |d| d.text_size(px(12.)))
            .child(half(left))
            .child(half(right));
        self.rows.push(Part::Pair(line.into_any_element()));
        self
    }
    /// Appends a small reset button to the trailing edge of the previous row
    /// or heading.
    pub fn with_reset(mut self, reset: Option<theme::Highlight>) -> Self {
        if let Some(Part::Row(_, button) | Part::Heading(_, button)) = self.rows.last_mut() {
            *button = reset.map(IntoElement::into_any_element);
        }
        self
    }
    pub fn gap(mut self) -> Self {
        self.rows.push(Part::Gap);
        self
    }
    pub fn section(mut self, title: String) -> Self {
        let t = theme::look();
        let heading = col().px(px(12.)).pb(px(2.)).child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.soft)
                .child(title),
        );
        self.rows
            .push(Part::Heading(heading.into_any_element(), None));
        self
    }
    pub fn note(mut self, text: impl IntoElement) -> Self {
        let t = theme::look();
        let note = div()
            .px(px(12.))
            .pb(px(9.))
            .text_size(px(11.))
            .text_color(t.soft)
            .child(text);
        self.rows.push(Part::Note(note.into_any_element()));
        self
    }
    /// A sentence with a button after it.
    pub fn status(
        self,
        label: String,
        text: String,
        title: String,
        cmd: &'static str,
        cx: &mut Cx,
    ) -> Self {
        self.row(
            label,
            row()
                .gap(px(8.))
                .when(!text.is_empty(), |d| d.child(div().child(text)))
                .child(view::button(title, cmd, cx).h(px(21.))),
        )
    }
}
impl RenderOnce for Form {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let all = col().text_size(px(13.));
        let t = theme::look();
        let mut groups = vec![];
        let mut card: Vec<AnyElement> = vec![];
        let end = |card: &mut Vec<AnyElement>, groups: &mut Vec<AnyElement>| {
            if !card.is_empty() {
                let card = col()
                    .rounded(theme::round(12.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(t.line)
                    .bg(t.hover)
                    .children(card.drain(..));
                groups.push(card.into_any_element())
            }
        };
        for part in self.rows {
            match part {
                Part::Heading(element, reset) => {
                    end(&mut card, &mut groups);
                    let first = groups.is_empty();
                    let heading = row()
                        .when(!first, |d| d.mt(px(8.)))
                        .h(px(16.))
                        .pr(px(8.))
                        .child(div().flex_1().child(element))
                        .children(reset);
                    groups.push(heading.into_any_element())
                }
                Part::Gap => end(&mut card, &mut groups),
                Part::Note(element) | Part::Pair(element) => card.push(element),
                Part::Row(element, reset) => {
                    if !card.is_empty() {
                        let rule = div().h(px(1.)).mx(px(12.)).flex_shrink_0().bg(t.line);
                        card.push(rule.into_any_element())
                    }
                    let none = || div().size(px(20.)).flex_shrink_0().into_any_element();
                    let line = match reset.or_else(|| self.resettable.then(none)) {
                        Some(btn) => row()
                            .w_full()
                            .gap(px(4.))
                            .pr(px(8.))
                            .child(div().flex_1().min_w_0().child(element))
                            .child(btn)
                            .into_any_element(),
                        None => element,
                    };
                    card.push(line)
                }
            }
        }
        end(&mut card, &mut groups);
        all.gap(px(8.)).children(groups)
    }
}
/// A small icon button to revert a single modified setting to its default.
pub fn reset_button(
    id: impl Into<ElementId>,
    tooltip: String,
    cx: &mut Cx,
    on_reset: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
) -> theme::Highlight {
    let t = theme::look();
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(tooltip.clone())
        .flex_shrink_0()
        .justify_center()
        .size(px(20.))
        .rounded(theme::round(5.))
        .child(symbol("arrow.counterclockwise", 10., t.soft))
        .tooltip(view::tip(tooltip))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(move |app, _, w, cx| {
            on_reset(app, w, cx);
            cx.notify()
        }))
        .highlight(rgba(0), t.pressed, false)
}
/// Choices in a menu of the system; the button says which one is on.
pub fn menu_button(
    id: &'static str,
    choices: impl Fn(&Browser) -> Vec<Choice> + 'static,
    app: &Browser,
    cx: &mut Cx,
) -> theme::Highlight {
    let t = theme::look();
    let shown = choices(app)
        .into_iter()
        .find(|c| c.on)
        .map(|c| c.title)
        .unwrap_or_default();
    row()
        .id(id)
        .role(Role::ComboBox)
        .aria_label(shown.clone())
        .h(px(22.))
        .max_w_full()
        .pl(px(9.))
        .pr(px(6.))
        .gap(px(6.))
        .rounded(theme::round(6.))
        .child(div().truncate().child(shown))
        .child(symbol("chevron.up.chevron.down", 9., t.soft))
        .on_click(cx.listener(move |app, _, w, cx| {
            let mut m = context::Choices::default();
            for c in choices(app) {
                m.line(c.title, true, Some(c.on), None, c.set);
            }
            m.open(w, cx)
        }))
        // In a row of its own it is only as wide as what it says.
        .flex_shrink_0()
        .highlight(t.button, t.pressed, false)
}
pub fn checkbox(
    id: &'static str,
    title: String,
    on: bool,
    cx: &mut Cx,
    toggle: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    check_row(check_label(&title, on), id, title, on, cx, toggle)
}
fn check_label(title: &str, on: bool) -> Div {
    row()
        .gap(px(6.))
        .child(tick(on))
        .child(div().min_w_0().child(title.to_owned()))
}
fn check_row(
    line: Div,
    id: &'static str,
    title: String,
    on: bool,
    cx: &mut Cx,
    toggle: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    let t = theme::look();
    line.id(id)
        .role(Role::CheckBox)
        .aria_label(title)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .w_full()
        .rounded(theme::round(5.))
        .hover(move |s| s.bg(t.hover))
        .on_click(cx.listener(move |app, _, w, cx| {
            toggle(app, w, cx);
            cx.notify()
        }))
}
pub fn tick(on: bool) -> Div {
    let t = theme::look();
    div()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .size(px(15.))
        .rounded(px(4.))
        .border_1()
        .border_color(if on { t.accent } else { t.faint })
        .bg(if on { t.accent } else { t.field })
        .when(on, |d| {
            d.child(theme::arrive(
                symbol("checkmark", 9., view::on_accent(&t)),
                "check",
                point(0., 1.),
                t.theme.quick,
            ))
        })
}
/// Commands in words next to each other, one of them on.
pub fn words(choices: Vec<(&'static str, bool)>, cx: &mut Cx) -> Div {
    let t = theme::look();
    row()
        .p(px(2.))
        .gap(px(2.))
        .rounded(theme::round(7.))
        .bg(t.button)
        .children(choices.into_iter().map(|(cmd, on)| {
            row()
                .id(cmd)
                .role(Role::RadioButton)
                .aria_label(tr(cmd))
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .min_w(px(58.))
                .h(px(20.))
                .px(px(9.))
                .justify_center()
                .rounded(theme::round(5.))
                .text_size(px(12.))
                .text_color(if on { t.ink } else { t.soft })
                .child(tr(cmd))
                .on_click(cx.listener(move |app, _, w, cx| app.run(cmd, w, cx)))
                .highlight(
                    if on { t.pressed } else { rgba(0) },
                    if on { t.pressed } else { t.hover },
                    on,
                )
        }))
}
/// Symbols next to each other, one of them on.
pub fn segments(choices: Vec<(&'static str, &'static str, bool)>, cx: &mut Cx) -> Div {
    let t = theme::look();
    row().child(
        row()
            .p(px(2.))
            .gap(px(2.))
            .rounded(theme::round(7.))
            .bg(t.button)
            .children(choices.into_iter().map(|(cmd, icon, on)| {
                row()
                    .id(cmd)
                    .role(Role::RadioButton)
                    .aria_label(tr(cmd))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .w(px(38.))
                    .h(px(20.))
                    .justify_center()
                    .rounded(theme::round(5.))
                    .when(on, |d| {
                        d.child(theme::emphasize(
                            div()
                                .absolute()
                                .inset_0()
                                .rounded(theme::round(5.))
                                .bg(t.accent),
                            "segment",
                        ))
                    })
                    .relative()
                    .child(
                        symbol(icon, 12., if on { view::on_accent(&t) } else { t.ink }).relative(),
                    )
                    .tooltip(view::tip(tr(cmd)))
                    .on_click(cx.listener(move |app, _, w, cx| app.run(cmd, w, cx)))
                    .highlight(rgba(0), t.hover, false)
            })),
    )
}
