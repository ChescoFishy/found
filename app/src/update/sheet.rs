//! What there is to see of an update.
use super::*;
use locale::trf;
use theme::look;
use view::{button, col, main_button, row, symbol};

/// Lines of notes, each with a dot unless it is a heading.
fn news(text: &str) -> impl Iterator<Item = (bool, &str)> {
    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    lines.map(|l| match l.strip_prefix("- ") {
        Some(point) => (true, point),
        None => (false, l.trim_start_matches(['#', ' '])),
    })
}
fn words(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Silence(why) => {
            let hint = tr("Check your internet connection and try again.");
            if why.is_empty() {
                hint
            } else {
                format!("{hint}\n{why}")
            }
        }
        Trouble::Nonsense => tr("GitHub answered with something Found does not understand."),
        Trouble::Fake => tr(
            "The download is damaged or was not signed by the maker of Found, so it was thrown away.",
        ),
        Trouble::Place => tr(
            "Found can only replace itself where it is installed. Move it to the Applications folder, open it from there and try again.",
        ),
        Trouble::Refused(why) => {
            format!(
                "{}\n{why}",
                tr(
                    "macOS did not let Found replace itself. You can install the new version by hand."
                )
            )
        }
        Trouble::Stopped => String::new(),
    }
}
fn bar(part: f32) -> Div {
    let t = look();
    let done = div().h_full().w(relative(part)).rounded_full().bg(t.accent);
    div()
        .h(px(4.))
        .w_full()
        .rounded_full()
        .bg(t.button)
        .child(done)
}
impl Browser {
    pub fn update_sheet(&self, w: &mut Window, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let state = cx.global::<Updates>().state.clone();
        let icon = match &state {
            State::Failed(..) => "exclamationmark.triangle.fill",
            _ => "folder.fill",
        };
        let buttons = || row().flex_wrap().justify_end().gap(px(8.));
        let title = |key: &str, r: &Release| trf(key, &[&r.version]);
        match state {
            State::Idle | State::Asking => self
                .message_box(icon, tr("Looking for updates…"), String::new())
                .child(buttons().child(button(tr("Close"), "Dismiss", cx))),
            State::Newest => self
                .message_box(
                    icon,
                    tr("Found is up to date"),
                    trf("Version %@ is the newest one.", &[&VERSION]),
                )
                .child(buttons().child(main_button(tr("Close"), "Dismiss", cx))),
            State::Developer => self
                .message_box(
                    icon,
                    tr("Developer build"),
                    tr("Developer builds do not install updates automatically."),
                )
                .child(buttons().child(main_button(tr("Close"), "Dismiss", cx))),
            State::Found(r) => {
                let size = platform::bytes(Some(r.size));
                let detail = trf(
                    "You have version %1$@. The download is %2$@, and Found opens again with your windows.",
                    &[&VERSION, &size],
                );
                let lines = news(r.news()).map(|(point, text)| {
                    row()
                        .items_start()
                        .gap(px(6.))
                        .when(point, |d| d.child(div().text_color(t.soft).child("•")))
                        .when(!point, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(div().flex_1().min_w_0().child(text.to_owned()))
                });
                let lines: Vec<_> = lines.collect();
                self.message_box(icon, title("Found %@ is available", &r), detail)
                    .when(!lines.is_empty(), |d| {
                        d.child(
                            col()
                                .id("news")
                                .max_h(px(210.))
                                .overflow_y_scroll()
                                .p(px(12.))
                                .gap(px(5.))
                                .rounded(theme::round(10.))
                                .bg(t.hover)
                                .text_size(px(12.))
                                .children(lines),
                        )
                    })
                    .child(
                        row()
                            .flex_wrap()
                            .justify_end()
                            .gap(px(8.))
                            .child(button(tr("Skip This Version"), "Skip This Version", cx))
                            .child(div().flex_1())
                            .child(button(tr("Later"), "Dismiss", cx))
                            .child(main_button(
                                tr("Install and Relaunch"),
                                "Install and Relaunch",
                                cx,
                            )),
                    )
            }
            State::Loading(r, got) => {
                let part = (got as f32 / r.size as f32).min(1.);
                let detail = if got >= r.size {
                    tr("Checking the download…")
                } else {
                    trf(
                        "%1$@ of %2$@",
                        &[&platform::bytes(Some(got)), &platform::bytes(Some(r.size))],
                    )
                };
                let part = theme::distance("update-progress", part, w);
                self.message_box(icon, title("Downloading Found %@", &r), detail)
                    .child(bar(part))
                    .child(
                        buttons()
                            .child(button(tr("Cancel"), "Stop Update", cx))
                            .child(button(tr("Continue in the Background"), "Dismiss", cx)),
                    )
            }
            State::Ready(r, ..) => {
                let busy = is_busy(cx);
                let detail = if busy {
                    tr("Found is still working on files. Relaunch it when that is done.")
                } else {
                    tr("Found opens again with your windows.")
                };
                self.message_box(icon, title("Found %@ is ready", &r), detail)
                    .child(
                        buttons()
                            .child(button(tr("Later"), "Dismiss", cx))
                            .child(if busy {
                                view::disabled_button(tr("Relaunch Now"), "Relaunch Now")
                            } else {
                                main_button(tr("Relaunch Now"), "Relaunch Now", cx)
                            }),
                    )
            }
            State::Failed(trouble, release) => {
                let title = if release.is_some() {
                    tr("Found could not be updated")
                } else {
                    tr("Found could not look for updates")
                };
                let again = if release.is_some() {
                    "Install and Relaunch"
                } else {
                    "Check for Updates…"
                };
                self.message_box(icon, title, words(&trouble)).child(
                    buttons()
                        .child(button(tr("Close"), "Dismiss", cx))
                        .child(button(tr("Open Download Page"), "Open Download Page", cx))
                        .child(main_button(tr("Try Again"), again, cx)),
                )
            }
        }
    }
    /// What Return does in the sheet: go on, or close it.
    pub fn accept_update(&mut self, w: &mut Window, cx: &mut Cx) {
        let busy = is_busy(cx);
        let cmd = match &cx.global::<Updates>().state {
            State::Found(_) => "Install and Relaunch",
            State::Ready(..) if !busy => "Relaunch Now",
            State::Newest | State::Developer => "Dismiss",
            State::Failed(_, Some(_)) => "Install and Relaunch",
            State::Failed(_, None) => "Check for Updates…",
            _ => return,
        };
        self.run(cmd, w, cx)
    }
    /// Says in the corner that there is something new, without getting in the way.
    pub fn update_card(&self, cx: &mut Cx) -> Option<AnyElement> {
        let t = look();
        let all = cx.global::<Updates>();
        let title = match &all.state {
            _ if !all.card || self.panel == PANEL => return None,
            State::Found(r) => trf("Found %@ is available", &[&r.version]),
            State::Ready(r, ..) => trf("Found %@ is ready", &[&r.version]),
            State::Failed(_, Some(_)) => tr("Found could not be updated"),
            _ => return None,
        };
        let close = div()
            .id("hide-update")
            .role(Role::Button)
            .aria_label(tr("Later"))
            .child(symbol("xmark.circle.fill", 16., t.soft))
            .on_click(cx.listener(|app, _, w, cx| app.run("Hide Update", w, cx)));
        let card = row()
            .id("update")
            .role(Role::Status)
            .aria_label(title.clone())
            .w(px(300.))
            .pl(px(14.))
            .pr(px(12.))
            .py(px(10.))
            .gap(px(10.))
            .rounded(theme::round(18.))
            .bg(t.panel)
            .text_color(t.ink)
            .border_1()
            .border_color(t.line)
            .shadow_lg()
            .occlude()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(button(tr("See Update"), "See Update", cx))
            .child(close);
        Some(theme::arrive(card, "update", point(0., 7.), t.theme.standard).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn notes_are_points_and_headings() {
        let lines: Vec<_> = news("# New\n\n- One\n-two\n").collect();
        assert_eq!(lines, [(false, "New"), (true, "One"), (false, "-two")]);
    }
}
