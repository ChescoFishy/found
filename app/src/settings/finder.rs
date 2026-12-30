//! Which of Finder's work Found does, and what each part of it means. macOS has
//! the last word on most of it, so what is on is asked and not remembered.
use super::*;
use stand_in::Part;
use view::{button, row, symbol};

pub const PAGE: &str = "Finder";

impl Browser {
    pub(super) fn finder_page(&mut self, cx: &mut Cx) -> Form {
        self.watch_stand_in(cx);
        let whole = stand_in::is_whole(cx);
        let form = Form::default()
            .toggle(
                "stand-in-all",
                tr("Use Found instead of Finder"),
                whole,
                cx,
                move |_, _, cx| cx.defer(move |cx| stand_in::set(&stand_in::ALL, !whole, cx)),
            )
            .note(tr("Turns on everything below. macOS doesn’t let anyone remove Finder, so it stays in the Dock and keeps the desktop. Found takes over from it wherever another app can."));
        let part = |form: Form, part: Part, cx: &mut Cx| {
            let on = stand_in::is_on(part, cx);
            let form = form
                .toggle(part.id(), tr(part.title()), on, cx, move |_, _, cx| {
                    cx.defer(move |cx| stand_in::set(&[part], !on, cx))
                })
                .note(tr(part.note()));
            match stand_in::trouble(part, cx) {
                Some(text) => {
                    let cmd = match part {
                        Part::Login => "Open Login Items",
                        _ => "Open Automation Settings",
                    };
                    form.item(
                        row()
                            .px(px(12.))
                            .py(px(8.))
                            .gap(px(10.))
                            .child(symbol("exclamationmark.triangle", 13., theme::look().ink))
                            .child(div().flex_1().min_w_0().text_size(px(12.)).child(tr(text)))
                            .child(button(tr("Open System Settings"), cmd, cx).h(px(21.))),
                    )
                }
                None => form,
            }
        };
        let form = form.section(tr("Folders and Files"));
        let form = part(form, Part::Windows, cx);
        let form = part(form, Part::Files, cx).section(tr("Archives"));
        let form = part(form, Part::Archives, cx)
            .note(tr("To make a .zip, right-click files in another app and choose Services > Compress with Found. Found opens .rar files but can’t make them: that format has an owner."))
            .section(tr("Always There"));
        let form = part(form, Part::Login, cx);
        let form = part(form, Part::MenuBar, cx)
            .section(tr("What Finder Keeps"))
            .item(
                div()
                    .px(px(12.))
                    .py(px(9.))
                    .text_size(px(12.))
                    .child(tr("The desktop, the Trash, AirDrop, the windows to open and save files, and its icon in the Dock.")),
            );
        if stand_in::is_any(cx) {
            form.status(
                tr("Use Finder for everything again:"),
                String::new(),
                tr("Go Back to Finder"),
                "Go Back to Finder",
                cx,
            )
        } else {
            form
        }
    }
    pub(super) fn finder_command(&mut self, cmd: &str, cx: &mut Cx) -> bool {
        match cmd {
            "Go Back to Finder" => cx.defer(|cx| stand_in::set(&stand_in::ALL, false, cx)),
            "Open Login Items" => stand_in::repair(Part::Login),
            "Open Automation Settings" => stand_in::repair(Part::Windows),
            _ => return false,
        }
        true
    }
}
