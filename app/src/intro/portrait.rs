//! A window of Found in the look it is asked for, large enough to judge type,
//! folders, selection and spacing by.
use super::*;
use theme::{Icons, Look, ToolStyle, over, plate};

fn solid(color: Rgba) -> Rgba {
    Rgba { a: 1., ..color }
}
const CORNER: f32 = 12.;
const SIDE: f32 = 132.;
const TOP: f32 = 40.;

pub fn portrait(t: &Look, room: Bounds<f32>, native: Option<&platform::Picture>) -> Div {
    let ground = solid(t.window);
    let bar = t.path_bar();
    let theme = t.theme;
    let strip = || path(t, &bar);
    at(
        room.origin.x,
        room.origin.y,
        room.size.width,
        room.size.height,
    )
    .flex()
    .rounded(px(CORNER))
    .overflow_hidden()
    .bg(ground)
    .text_color(t.ink)
    .font_family(theme.family)
    .shadow_2xl()
    .child(side(t))
    .child(
        col()
            .flex_1()
            .min_w_0()
            .h_full()
            // Children are not cut to the round corners by themselves.
            .rounded_r(px(CORNER))
            .when(theme.modern, |d| d.bg(over(t.toolbar_base(), ground)))
            .child(head(t))
            .when(t.bar_shown && bar.top, |d| d.child(strip()))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .m(px(theme.margin))
                    .rounded(px(theme.corner))
                    .when(!t.bar_shown || bar.top, |d| d.rounded_br(px(CORNER)))
                    .when(theme.outlined, |d| d.border_1().border_color(t.line))
                    .bg(over(t.list, ground))
                    .child(files(t, native)),
            )
            .when(t.bar_shown && !bar.top, |d| d.child(strip())),
    )
    .child(
        row()
            .absolute()
            .left(px(14.))
            .top(px(14.))
            .gap(px(7.))
            .children(
                [0xFF5F57, 0xFEBC2E, 0x28C840]
                    .map(|c| div().size(px(10.)).rounded_full().bg(rgb(c))),
            ),
    )
    .child(
        div()
            .absolute()
            .inset_0()
            .rounded(px(CORNER))
            .border_1()
            .border_color(t.line),
    )
}
fn side(t: &Look) -> Div {
    let s = &t.theme.side;
    let places = [
        ("Desktop", "menubar.dock.rectangle"),
        ("Documents", "doc"),
        ("Downloads", "arrow.down.circle"),
        ("Pictures", "photo"),
    ];
    let ground = solid(t.window);
    let side_bg = over(t.sidebar, ground);
    let places = places.into_iter().enumerate().map(|(i, (name, icon))| {
        let on = i == 1;
        let size = s.icon.min(14.);
        let under = if on {
            over(t.side_selection, side_bg)
        } else {
            side_bg
        };
        let ink = if on { t.side_chosen } else { t.side_ink };
        let color = if on && !t.theme.modern {
            ink
        } else if on {
            Look::legible(t.side_icon, under, ink)
        } else {
            t.side_icon
        };
        let icon = match s.icons {
            Icons::Outline => symbol(icon, size, color),
            Icons::Filled => {
                let filled = format!("{icon}.fill");
                // Not every symbol has a filled one.
                let there = platform::symbol(&filled, size, color).is_some();
                symbol(if there { &filled } else { icon }, size, color)
            }
            Icons::Tile(corner) => row()
                .size(px(size + 5.))
                .justify_center()
                .rounded(px(corner))
                .bg(color)
                .child(symbol(
                    icon,
                    size * 0.72,
                    Look::legible(under, color, theme::foreground(color)),
                )),
        };
        row()
            .relative()
            .h(px(s.row.clamp(20., 30.)))
            .when(on, |d| {
                d.child(plate(
                    s.mark,
                    0.,
                    t.side_selection,
                    Some(t.side_mark),
                    [false; 2],
                ))
            })
            .child(
                row()
                    .relative()
                    .px(px(8.))
                    .gap(px(6.))
                    .child(div().w(px(19.)).flex().justify_center().child(icon))
                    .child(
                        div()
                            .text_size(px(s.size.min(13.)))
                            .font_weight(s.weight)
                            .text_color(if on { t.side_chosen } else { t.side_ink })
                            .child(tr(name)),
                    ),
            )
    });
    col()
        .w(px(SIDE))
        .h_full()
        .flex_shrink_0()
        .overflow_hidden()
        .rounded_l(px(CORNER))
        .bg(t.side_fill())
        .border_r_1()
        .border_color(t.divider)
        .pt(px(TOP + 2.))
        .px(px(8.))
        .child(
            div()
                .px(px(8.))
                .pb(px(4.))
                .text_size(px(s.header.min(12.)))
                .font_weight(s.header_weight)
                .text_color(t.side_soft)
                .child(tr("Favorites")),
        )
        .children(places)
}
fn head(t: &Look) -> Div {
    let tools = ["square.grid.2x2", "list.bullet", "rectangle.split.3x1"];
    row()
        .h(px(TOP))
        .flex_shrink_0()
        .px(px(12.))
        .gap(px(10.))
        .rounded_tr(px(CORNER))
        .bg(t.head_fill())
        .child(symbol("chevron.left", 13., t.soft))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .child(t.theme.name),
        )
        .map(|d| {
            let plate = || {
                row()
                    .h(px(26.))
                    .px(px(10.))
                    .gap(px(11.))
                    .rounded(px(if t.theme.modern { 13. } else { 6. }))
                    .map(|d| match t.tools {
                        ToolStyle::Tray => d.bg(t.tool_fill()),
                        ToolStyle::Bare => d.px(px(2.)),
                        ToolStyle::Outline => d
                            .rounded(px(t.theme.chrome.corner))
                            .border_1()
                            .border_color(t.line),
                    })
                    .when(t.theme.modern && t.tools == ToolStyle::Tray, theme::raised)
            };
            let tools = tools.map(|name| symbol(name, 12., t.tool_ink(true)));
            if t.theme.chrome.glass_tools {
                // Finder gives each of them a plate of its own.
                d.child(
                    row()
                        .gap(px(6.))
                        .children(tools.map(|tool| plate().child(tool))),
                )
            } else {
                d.child(plate().children(tools))
            }
        })
}
fn files(t: &Look, native: Option<&platform::Picture>) -> Div {
    let theme = t.theme;
    let l = &theme.list;
    let names = [
        ("Invoices", "", "48 MB", true),
        ("Photos", "", "12.6 GB", true),
        ("Receipts", "", "9 MB", true),
        ("Newsletter", ".pdf", "3.1 MB", false),
        ("Budget", ".xlsx", "84 KB", false),
        ("Presentation", ".key", "22 MB", false),
        ("Taxes", "", "61 MB", true),
        ("Contract.pdf", "", "1.2 MB", false),
        ("Notes.txt", "", "4 KB", false),
    ];
    let high = l.row.clamp(20., 30.) + l.gap.min(4.);
    let side = l.icon.clamp(14., 20.);
    let table = theme.chrome.table;
    let title = |name: &str| {
        div()
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .child(tr(name))
    };
    let head = row()
        .flex_shrink_0()
        .h(px(24.))
        .px(px(l.mark.inset() + 8.))
        .mb(px(4.))
        .border_b_1()
        .border_color(t.line)
        .text_color(t.soft)
        .child(title("Name").pl(px(27.)).flex_1().text_color(t.ink))
        .child(title("Size"));
    // Finder draws its stripes on where there are no more files.
    let rest = (names.len()..18).filter(|_| table).map(|i| {
        div()
            .relative()
            .flex_shrink_0()
            .h(px(high))
            .when_some(t.stripe.filter(|_| i % 2 == 1), |d, stripe| {
                d.child(plate(l.mark, 0., stripe, None, [false; 2]))
            })
    });
    col()
        .size_full()
        .when_else(table, |d| d.child(head), |d| d.pt(px(4.)))
        .children(names.into_iter().enumerate().map(|(i, file)| {
            let (name, ending, size, dir) = file;
            let on = i == 1;
            let ink = if on { t.chosen } else { t.ink };
            let picture = match (dir, theme::folder(t, side), native) {
                (true, Some(art), _) => platform::paint(art).size(px(side)).into_any_element(),
                (true, None, Some(p)) => platform::paint(p.image.clone()).size(px(side)).into_any_element(),
                (true, None, None) => div().into_any_element(),
                _ => page(side * 0.68, false).into_any_element(),
            };
            row()
                .relative()
                .flex_shrink_0()
                .h(px(high))
                .when_some(t.stripe.filter(|_| i % 2 == 1), |d, stripe| {
                    d.child(plate(l.mark, l.gap.min(4.), stripe, None, [false; 2]))
                })
                .when_some(t.row_line, |d, line| {
                    let edge = div().absolute().left_0().right_0().bottom_0();
                    d.child(edge.h(px(1.)).bg(line))
                })
                .when(on, |d| {
                    d.child(plate(
                        l.mark,
                        l.gap.min(4.),
                        t.chosen_fill(),
                        Some(t.mark),
                        [false; 2],
                    ))
                })
                .child(
                    row()
                        .relative()
                        .size_full()
                        .px(px(l.mark.inset().max(6.) + 8.))
                        .gap(px(7.))
                        .child(
                            div()
                                .w(px(20.))
                                .flex()
                                .flex_shrink_0()
                                .justify_center()
                                .child(picture),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(theme.name_size))
                                .font_weight(t.weight(dir))
                                .text_color(ink)
                                .child(format!("{}{ending}", tr(name))),
                        )
                        .child(
                            div()
                                .font_family(theme.details)
                                .text_size(px(theme.detail_size))
                                .text_color(if on { t.chosen_soft } else { t.soft })
                                .child(size),
                        ),
                )
        }))
        .children(rest)
}
fn path(t: &Look, b: &theme::Bar) -> Div {
    let step = |name: String| {
        div()
            .px(px(if b.plates { 6. } else { 0. }))
            .rounded(px(b.step_corner))
            .when(b.plates, |d| d.bg(t.button))
            .child(name)
    };
    let status = t.theme.chrome.status_height > 0.;
    let bar = row()
        .flex_shrink_0()
        .h(px(b.height.min(28.)))
        .px(px(12.))
        .gap(px(6.))
        .text_size(px(b.size))
        .text_color(t.soft)
        .bg(t.bar_fill())
        .when_else(
            b.margin > 0.,
            |d| d.m(px(b.margin.min(6.))).rounded(px(b.corner.min(14.))),
            |d| d.when(!b.top && !status, |d| d.rounded_br(px(CORNER))),
        )
        .when(b.outlined, |d| d.border_1().border_color(t.line))
        .when(b.line, |d| {
            d.border_color(t.divider)
                .when_else(b.top, |d| d.border_b_1(), |d| d.border_t_1())
        })
        .child(step(tr("Documents")))
        .child(if b.slash { "/" } else { "›" })
        .child(step(tr("Photos")));
    div().flex_shrink_0().child(bar).when(status, |d| {
        d.child(
            row()
                .h(px(24.))
                .justify_center()
                .rounded_br(px(CORNER))
                .bg(t.bar_fill())
                .border_t_1()
                .border_color(t.divider)
                .text_size(px(b.size))
                .text_color(t.soft)
                .child(locale::trf("%d items", &[&9])),
        )
    })
}
