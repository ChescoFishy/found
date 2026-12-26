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
#[derive(IntoElement)]
pub struct Form {
    rows: Vec<AnyElement>,
    label: f32,
}
impl Form {
    pub fn new(label: f32) -> Self {
        Self {
            rows: vec![],
            label,
        }
    }
    pub fn row(mut self, label: impl Into<SharedString>, control: impl IntoElement) -> Self {
        let line = row()
            .items_start()
            .gap(px(8.))
            .child(
                div()
                    .w(px(self.label))
                    .flex_shrink_0()
                    .pt(px(2.))
                    .text_right()
                    .child(label.into()),
            )
            .child(div().flex_1().min_w_0().child(control));
        self.rows.push(line.into_any_element());
        self
    }
    pub fn gap(mut self) -> Self {
        self.rows.push(div().h(px(6.)).into_any_element());
        self
    }
    pub fn note(self, text: String) -> Self {
        let t = theme::look();
        self.row(
            "",
            div()
                .max_w(px(330.))
                .text_size(px(11.))
                .text_color(t.soft)
                .child(text),
        )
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
        col().gap(px(8.)).text_size(px(13.)).children(self.rows)
    }
}
/// Choices in a menu of the system; the button says which one is on.
pub fn menu_button(
    id: &'static str,
    choices: impl Fn(&Browser) -> Vec<Choice> + 'static,
    app: &Browser,
    cx: &mut Cx,
) -> Stateful<Div> {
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
        .rounded(px(6.))
        .bg(t.button)
        .hover(move |s| s.bg(t.pressed))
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
}
pub fn checkbox(
    id: &'static str,
    title: String,
    on: bool,
    cx: &mut Cx,
    toggle: impl Fn(&mut Browser, &mut Window, &mut Cx) + 'static,
) -> Stateful<Div> {
    let t = theme::look();
    row()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(title.clone())
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .gap(px(6.))
        .child(tick(on))
        // Longer in some languages: then it goes on below.
        .child(div().min_w_0().child(title))
        .hover(move |s| s.text_color(t.ink))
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
        .when(on, |d| d.child(symbol("checkmark", 9., view::on_accent(t))))
}
/// Symbols next to each other, one of them on.
pub fn segments(choices: Vec<(&'static str, &'static str, bool)>, cx: &mut Cx) -> Div {
    let t = theme::look();
    row().child(
        row()
            .p(px(2.))
            .gap(px(2.))
            .rounded(px(7.))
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
                    .rounded(px(5.))
                    .when(on, |d| d.bg(t.accent))
                    .when(!on, |d| d.hover(move |s| s.bg(t.hover)))
                    .child(symbol(
                        icon,
                        12.,
                        if on { view::on_accent(t) } else { t.ink },
                    ))
                    .tooltip(view::tip(tr(cmd)))
                    .on_click(cx.listener(move |app, _, w, cx| app.run(cmd, w, cx)))
            })),
    )
}
