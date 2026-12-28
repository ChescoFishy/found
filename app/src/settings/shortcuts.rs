//! Keyboard shortcut configuration page in Settings: search commands by name
//! or by key combination, record new hotkeys, resolve conflicts, and reset defaults.
use super::*;
use locale::trf;
use theme::look;
use view::{button, col, disabled_button, main_button, row, symbol, tip};

#[derive(Clone, Debug, PartialEq, Eq)]
struct ShortcutConflict {
    cmd: &'static str,
    key: String,
    other: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum KeyFilter {
    Exact(String),
    Base(String),
}

impl KeyFilter {
    fn from_keystroke(k: &Keystroke) -> Option<Self> {
        if let Some(exact) = menu::recordable_key(k) {
            return Some(Self::Exact(exact));
        }
        menu::base_key(k).map(Self::Base)
    }
    fn matches(&self, cmd: &str, overrides: &HashMap<String, String>) -> bool {
        match self {
            Self::Exact(key) => menu::matches_key(cmd, key, overrides),
            Self::Base(base) => menu::matches_base_key(cmd, base, overrides),
        }
    }
    fn label(&self) -> String {
        match self {
            Self::Exact(key) | Self::Base(key) => menu::glyphs(key),
        }
    }
}

#[derive(Default)]
pub struct HotkeyEditor {
    recording: Option<&'static str>,
    conflict: Option<ShortcutConflict>,
    notice: Option<String>,
    only_custom: bool,
    searching_by_key: bool,
    key_filter: Option<KeyFilter>,
    scroll: ScrollHandle,
    _intercept: Option<Subscription>,
}

impl HotkeyEditor {
    pub fn keep_interceptor(&mut self, sub: Subscription) {
        self._intercept = Some(sub);
    }
    pub fn is_recording(&self) -> bool {
        self.recording.is_some() || self.searching_by_key
    }
    pub fn cancel(&mut self) {
        self.recording = None;
        self.conflict = None;
        self.notice = None;
        self.searching_by_key = false;
    }
    fn clear_key_search(&mut self) {
        self.searching_by_key = false;
        self.key_filter = None;
    }
}

fn matches_text_filter(
    entry: &menu::Entry,
    query: &str,
    overrides: &HashMap<String, String>,
) -> bool {
    if query.is_empty() {
        return true;
    }
    let q = query.to_lowercase();
    let normalized_q = q.replace(['+', ' '], "-");
    let active = menu::active_key(entry.cmd, overrides);
    let glyphs = menu::glyphs(active);
    entry.title().to_lowercase().contains(&q)
        || entry.cmd.to_lowercase().contains(&q)
        || tr(entry.menu).to_lowercase().contains(&q)
        || entry.menu.to_lowercase().contains(&q)
        || glyphs.to_lowercase().contains(&q)
        || active.to_lowercase().contains(&q)
        || active.to_lowercase().contains(&normalized_q)
}

impl Browser {
    pub fn prepare_shortcuts_page(&mut self, cx: &mut Cx) {
        self.hotkeys.cancel();
        self.hotkeys.key_filter = None;
        self.input.update(cx, |input, _| {
            input.hint(tr("Filter shortcuts"));
            input.fill(String::new());
        });
    }
    fn start_recording_shortcut(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        self.hotkeys.recording = Some(cmd);
        self.hotkeys.searching_by_key = false;
        self.hotkeys.conflict = None;
        self.hotkeys.notice = None;
        w.focus(&self.focus, cx);
        cx.notify();
    }
    fn toggle_key_search(&mut self, w: &mut Window, cx: &mut Cx) {
        self.hotkeys.recording = None;
        self.hotkeys.conflict = None;
        self.hotkeys.notice = None;
        if self.hotkeys.searching_by_key {
            self.hotkeys.clear_key_search();
        } else {
            self.hotkeys.searching_by_key = true;
            self.hotkeys.key_filter = None;
            self.input.update(cx, |input, _| input.fill(String::new()));
            w.focus(&self.focus, cx);
        }
        cx.notify();
    }
    fn apply_shortcut(&mut self, cmd: &'static str, key: String, cx: &mut Cx) {
        self.hotkeys.recording = None;
        self.hotkeys.notice = None;
        if menu::active_key(cmd, &self.settings.shortcuts) == key {
            self.hotkeys.conflict = None;
            cx.notify();
            return;
        }
        if let Some(other) = menu::conflict(cmd, &key, &self.settings.shortcuts) {
            self.hotkeys.conflict = Some(ShortcutConflict {
                cmd,
                key,
                other: other.cmd,
            });
            cx.notify();
            return;
        }
        self.hotkeys.conflict = None;
        self.settings.set_shortcut(cmd, &key);
        self.save(cx);
        cx.notify();
    }
    fn clear_shortcut(&mut self, cmd: &'static str, cx: &mut Cx) {
        self.hotkeys.recording = None;
        self.hotkeys.conflict = None;
        self.hotkeys.notice = None;
        self.settings.set_shortcut(cmd, "");
        self.save(cx);
        cx.notify();
    }
    pub fn resolve_shortcut_conflict(&mut self, cx: &mut Cx) {
        let Some(conflict) = self.hotkeys.conflict.take() else {
            return;
        };
        self.hotkeys.notice = None;
        self.settings.set_shortcut(conflict.other, "");
        self.settings.set_shortcut(conflict.cmd, &conflict.key);
        self.save(cx);
        cx.notify();
    }
    pub fn reset_all_shortcuts(&mut self, cx: &mut Cx) {
        self.hotkeys.cancel();
        self.settings.reset_shortcuts();
        self.save(cx);
        cx.notify();
    }
    /// Intercepts keystrokes in the settings window while recording a hotkey,
    /// searching by key, or confirming a conflict, before GPUI's keymap or
    /// macOS menus act on them.
    pub fn record_shortcut(&mut self, k: &Keystroke, cx: &mut Cx) -> bool {
        if self.page != Some("Shortcuts") || !self.panel.is_empty() {
            return false;
        }
        if let Some(cmd) = self.hotkeys.recording {
            if k.is_modifier_key() {
                return true;
            }
            let key = k.key.as_str();
            if key == "escape" && !k.modifiers.modified() {
                self.hotkeys.recording = None;
                self.hotkeys.notice = None;
                cx.notify();
                return true;
            }
            if matches!(key, "backspace" | "delete") && !k.modifiers.modified() {
                self.clear_shortcut(cmd, cx);
                return true;
            }
            match menu::recordable_key(k) {
                Some(canonical) => self.apply_shortcut(cmd, canonical, cx),
                None => {
                    self.hotkeys.notice = Some(tr("Include ⌘, ⌃, or ⌥, or use a function key."));
                    cx.notify();
                }
            }
            return true;
        }
        if self.hotkeys.searching_by_key {
            if k.is_modifier_key() {
                return true;
            }
            if k.key == "escape" && !k.modifiers.modified() {
                self.hotkeys.clear_key_search();
                cx.notify();
                return true;
            }
            if let Some(filter) = KeyFilter::from_keystroke(k) {
                self.hotkeys.key_filter = Some(filter);
                self.hotkeys.notice = None;
                cx.notify();
            }
            return true;
        }
        if self.hotkeys.conflict.is_some() {
            let key = k.key.as_str();
            if key == "escape" && !k.modifiers.modified() {
                self.hotkeys.conflict = None;
                cx.notify();
                return true;
            }
            if key == "enter" && !k.modifiers.modified() {
                self.resolve_shortcut_conflict(cx);
                return true;
            }
        }
        if self.hotkeys.key_filter.is_some() && k.key == "escape" && !k.modifiers.modified() {
            self.hotkeys.clear_key_search();
            cx.notify();
            return true;
        }
        false
    }
    pub fn shortcuts_page(&self, w: &Window, cx: &mut Cx) -> Div {
        let t = look();
        let query = self.input.read(cx).content.trim().to_string();
        let focused = self.input.focus_handle(cx).is_focused(w);
        let custom_count = self.settings.shortcuts.len();
        let key_search_active = self.hotkeys.searching_by_key || self.hotkeys.key_filter.is_some();
        let key_listening = self.hotkeys.searching_by_key;

        let search_content: AnyElement = if key_search_active {
            row()
                .id("key-search-area")
                .flex_1()
                .min_w_0()
                .h_full()
                .gap(px(6.))
                .when_some(self.hotkeys.key_filter.clone(), |d, filter| {
                    d.child(
                        row()
                            .h(px(18.))
                            .px(px(6.))
                            .rounded(theme::round(4.))
                            .bg(t.button)
                            .border_1()
                            .border_color(if key_listening { t.accent } else { t.line })
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.ink)
                            .child(filter.label()),
                    )
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(if key_listening && self.hotkeys.key_filter.is_none() {
                            t.accent_text
                        } else {
                            t.soft
                        })
                        .child(if self.hotkeys.key_filter.is_some() {
                            if key_listening {
                                tr("Press keys…")
                            } else {
                                String::new()
                            }
                        } else {
                            tr("Press a shortcut to search…")
                        }),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, w, cx| {
                        if !app.hotkeys.searching_by_key {
                            app.hotkeys.clear_key_search();
                            app.input.update(cx, |input, cx| {
                                input.set(String::new(), 0, w, cx);
                            });
                            cx.notify();
                        }
                    }),
                )
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_w_0()
                .child(self.input.clone())
                .into_any_element()
        };

        let key_btn_tip = if key_listening {
            tr("Stop searching by key")
        } else {
            tr("Search by key")
        };

        let key_search_button = row()
            .id("search-by-key")
            .role(Role::Button)
            .aria_label(key_btn_tip.clone())
            .aria_toggled(if key_listening {
                Toggled::True
            } else {
                Toggled::False
            })
            .justify_center()
            .flex_shrink_0()
            .size(px(20.))
            .rounded(theme::round(5.))
            .child(symbol(
                "keyboard",
                11.,
                if key_listening {
                    t.on_accent
                } else if self.hotkeys.key_filter.is_some() {
                    t.accent_text
                } else {
                    t.soft
                },
            ))
            .tooltip(tip(key_btn_tip))
            .on_click(cx.listener(|app, _, w, cx| {
                cx.stop_propagation();
                app.toggle_key_search(w, cx);
            }))
            .highlight(
                if key_listening { t.accent } else { rgba(0) },
                if key_listening {
                    t.accent_hover
                } else {
                    t.hover
                },
                false,
            );

        let show_clear = !query.is_empty() || key_search_active;
        let search_bar = row()
            .flex_1()
            .min_w_0()
            .h(px(26.))
            .pl(px(8.))
            .pr(px(4.))
            .gap(px(5.))
            .rounded(theme::round(7.))
            .bg(t.field)
            .border_1()
            .border_color(if focused || key_listening {
                t.accent
            } else {
                t.line
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|app, _, _, cx| {
                    if app.hotkeys.recording.is_some() || app.hotkeys.conflict.is_some() {
                        app.hotkeys.recording = None;
                        app.hotkeys.conflict = None;
                        app.hotkeys.notice = None;
                        cx.notify();
                    }
                }),
            )
            .child(symbol("magnifyingglass", 11., t.soft))
            .child(search_content)
            .when(show_clear, |d| {
                d.child(
                    row()
                        .id("clear-shortcut-filter")
                        .role(Role::Button)
                        .aria_label(tr("Clear"))
                        .justify_center()
                        .flex_shrink_0()
                        .size(px(16.))
                        .rounded_full()
                        .hover({
                            let hover = t.hover;
                            move |s| s.bg(hover)
                        })
                        .child(symbol("xmark.circle.fill", 11., t.soft))
                        .on_click(cx.listener(|app, _, w, cx| {
                            cx.stop_propagation();
                            app.hotkeys.clear_key_search();
                            app.input.update(cx, |input, cx| {
                                input.set(String::new(), 0, w, cx);
                            });
                            cx.notify();
                        })),
                )
            })
            .child(key_search_button);

        let scope_toggle = {
            let options = [("All", false), ("Custom", true)];
            row()
                .id("shortcut-scope")
                .role(Role::RadioGroup)
                .aria_label(tr("Filter shortcuts"))
                .flex_shrink_0()
                .p(px(2.))
                .gap(px(2.))
                .rounded(theme::round(7.))
                .bg(t.button)
                .text_size(px(11.))
                .children(options.map(|(label, only_custom)| {
                    let on = self.hotkeys.only_custom == only_custom;
                    row()
                        .id(SharedString::from(format!("scope-{label}")))
                        .role(Role::RadioButton)
                        .aria_label(tr(label))
                        .aria_toggled(if on { Toggled::True } else { Toggled::False })
                        .h(px(22.))
                        .px(px(10.))
                        .rounded(theme::round(5.))
                        .text_color(if on { t.ink } else { t.soft })
                        .child(tr(label))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.hotkeys.only_custom = only_custom;
                            app.hotkeys.cancel();
                            cx.notify();
                        }))
                        .highlight(rgba(0), if on { t.field } else { t.hover }, on)
                }))
        };

        let mut sections: Vec<(&'static str, Vec<&'static menu::Entry>)> = Vec::new();
        for entry in menu::entries() {
            if self.hotkeys.only_custom && !self.settings.shortcuts.contains_key(entry.cmd) {
                continue;
            }
            let matched = if let Some(filter) = &self.hotkeys.key_filter {
                filter.matches(entry.cmd, &self.settings.shortcuts)
            } else {
                matches_text_filter(entry, &query, &self.settings.shortcuts)
            };
            if !matched {
                continue;
            }
            if let Some(last) = sections.last_mut().filter(|(m, _)| *m == entry.menu) {
                last.1.push(entry);
            } else {
                sections.push((entry.menu, vec![entry]));
            }
        }

        let mut list_items: Vec<AnyElement> = Vec::new();
        for (sec_idx, (menu_name, entries)) in sections.into_iter().enumerate() {
            list_items.push(
                div()
                    .when(sec_idx > 0, |d| {
                        d.mt(px(8.)).pt(px(8.)).border_t_1().border_color(t.line)
                    })
                    .px(px(8.))
                    .pb(px(4.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.soft)
                    .child(tr(menu_name))
                    .into_any_element(),
            );
            for entry in entries {
                list_items.push(self.shortcut_row(entry, cx).into_any_element());
            }
        }

        let list = if list_items.is_empty() {
            let empty_text = if let Some(filter) = &self.hotkeys.key_filter {
                trf("No command uses “%@”.", &[&filter.label()])
            } else if self.hotkeys.only_custom && query.is_empty() {
                tr("No customized shortcuts yet.")
            } else {
                tr("No matching shortcuts.")
            };
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(theme::round(10.))
                .border_1()
                .border_color(t.line)
                .bg(t.list)
                .text_size(px(12.))
                .text_color(t.soft)
                .child(empty_text)
        } else {
            div()
                .flex_1()
                .min_h_0()
                .rounded(theme::round(10.))
                .border_1()
                .border_color(t.line)
                .bg(t.list)
                .overflow_hidden()
                .child(
                    col()
                        .id("shortcuts-list")
                        .role(Role::List)
                        .aria_label(tr("Shortcuts"))
                        .track_scroll(&self.hotkeys.scroll)
                        .size_full()
                        .overflow_y_scroll()
                        .p(px(6.))
                        .gap(px(1.))
                        .children(list_items),
                )
        };

        let banner = if let Some(conflict) = &self.hotkeys.conflict {
            let other_title = menu::entries()
                .find(|e| e.cmd == conflict.other)
                .map_or_else(|| tr(conflict.other), menu::Entry::title);
            let msg = trf(
                "“%1$@” is already used by “%2$@”.",
                &[&menu::glyphs(&conflict.key), &other_title],
            );
            Some(
                row()
                    .flex_shrink_0()
                    .px(px(10.))
                    .py(px(7.))
                    .gap(px(8.))
                    .rounded(theme::round(8.))
                    .bg(t.hover)
                    .border_1()
                    .border_color(t.line)
                    .child(symbol("exclamationmark.triangle.fill", 13., t.warning))
                    .child(div().flex_1().min_w_0().text_size(px(12.)).child(msg))
                    .child(
                        button(tr("Cancel"), "Cancel Shortcut Conflict", cx)
                            .h(px(22.))
                            .text_size(px(12.)),
                    )
                    .child(
                        main_button(tr("Replace"), "Replace Shortcut", cx)
                            .h(px(22.))
                            .text_size(px(12.)),
                    )
                    .into_any_element(),
            )
        } else if let Some(notice) = &self.hotkeys.notice {
            Some(
                row()
                    .flex_shrink_0()
                    .gap(px(6.))
                    .px(px(2.))
                    .text_size(px(11.))
                    .text_color(t.danger)
                    .child(symbol("exclamationmark.circle", 11., t.danger))
                    .child(notice.clone())
                    .into_any_element(),
            )
        } else if self.hotkeys.recording.is_some() {
            Some(
                div()
                    .flex_shrink_0()
                    .px(px(2.))
                    .text_size(px(11.))
                    .text_color(t.soft)
                    .child(tr("Press a key combination. Esc to cancel, ⌫ to clear."))
                    .into_any_element(),
            )
        } else if key_listening {
            Some(
                div()
                    .flex_shrink_0()
                    .px(px(2.))
                    .text_size(px(11.))
                    .text_color(t.soft)
                    .child(tr("Press any key combination to filter. Esc to exit."))
                    .into_any_element(),
            )
        } else {
            None
        };

        let status_text = match custom_count {
            0 => tr("All shortcuts are using defaults."),
            1 => tr("1 customized shortcut"),
            n => trf("%d customized shortcuts", &[&n]),
        };

        let reset_all = if custom_count > 0 {
            button(tr("Reset All"), "Reset Shortcuts", cx)
        } else {
            disabled_button(tr("Reset All"), "Reset Shortcuts")
        };

        col()
            .h(px(460.))
            .min_h_0()
            .gap(px(10.))
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(8.))
                    .child(search_bar)
                    .child(scope_toggle),
            )
            .child(list)
            .children(banner)
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(11.))
                            .text_color(t.soft)
                            .child(status_text),
                    )
                    .child(reset_all),
            )
    }
    fn shortcut_row(&self, entry: &'static menu::Entry, cx: &mut Cx) -> Stateful<Div> {
        let t = look();
        let cmd = entry.cmd;
        let title = entry.title();
        let active = menu::active_key(cmd, &self.settings.shortcuts);
        let is_custom = self.settings.shortcuts.contains_key(cmd);
        let is_recording = self.hotkeys.recording == Some(cmd);
        let glyphs = menu::glyphs(active);

        let pill_label = if is_recording {
            tr("Type shortcut…")
        } else if !glyphs.is_empty() {
            glyphs
        } else {
            tr("Add")
        };

        let accent_wash = Rgba {
            a: 0.14,
            ..t.accent
        };

        let recorder = row()
            .id(SharedString::from(format!("record-{cmd}")))
            .role(Role::Button)
            .aria_label(trf("Shortcut for %@", &[&title]))
            .justify_center()
            .h(px(22.))
            .min_w(px(if is_recording { 108. } else { 68. }))
            .px(px(9.))
            .rounded(theme::round(6.))
            .border_1()
            .border_color(if is_recording {
                t.accent
            } else if is_custom {
                Rgba {
                    a: 0.45,
                    ..t.accent
                }
            } else {
                t.line
            })
            .text_size(px(11.))
            .font_weight(if !active.is_empty() && !is_recording {
                FontWeight::MEDIUM
            } else {
                FontWeight::NORMAL
            })
            .text_color(if is_recording {
                t.accent_text
            } else if active.is_empty() {
                t.soft
            } else {
                t.ink
            })
            .child(pill_label)
            .on_click(cx.listener(move |app, _, w, cx| {
                if app.hotkeys.recording == Some(cmd) {
                    app.hotkeys.cancel();
                    cx.notify();
                } else {
                    app.start_recording_shortcut(cmd, w, cx);
                }
            }))
            .highlight(
                if is_recording {
                    accent_wash
                } else if active.is_empty() {
                    rgba(0)
                } else {
                    t.button
                },
                if is_recording { accent_wash } else { t.pressed },
                false,
            );

        let reset_tip = if entry.key.is_empty() {
            tr("Reset to default")
        } else {
            trf("Reset to %@", &[&menu::glyphs(entry.key)])
        };

        row()
            .id(SharedString::from(format!("shortcut-{cmd}")))
            .group("shortcut")
            .role(Role::ListItem)
            .aria_label(title.clone())
            .flex_shrink_0()
            .h(px(30.))
            .px(px(8.))
            .gap(px(8.))
            .rounded(theme::round(6.))
            .when(is_recording, |d| d.bg(accent_wash))
            .when(!is_recording, |d| {
                d.hover({
                    let hover = t.hover;
                    move |s| s.bg(hover)
                })
            })
            .child(
                row()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .child(div().truncate().text_size(px(13.)).child(title))
                    .when(is_custom, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .size(px(5.))
                                .rounded_full()
                                .bg(t.accent),
                        )
                    }),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(4.))
                    .when(is_custom && !is_recording, |d| {
                        d.child(
                            row()
                                .id(SharedString::from(format!("reset-{cmd}")))
                                .role(Role::Button)
                                .aria_label(reset_tip.clone())
                                .justify_center()
                                .size(px(20.))
                                .rounded(theme::round(5.))
                                .child(symbol("arrow.counterclockwise", 10., t.soft))
                                .tooltip(tip(reset_tip))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.apply_shortcut(cmd, entry.key.to_owned(), cx)
                                }))
                                .highlight(rgba(0), t.pressed, false),
                        )
                    })
                    .when(!active.is_empty() && !is_recording, |d| {
                        d.child(
                            row()
                                .id(SharedString::from(format!("clear-{cmd}")))
                                .role(Role::Button)
                                .aria_label(tr("Clear shortcut"))
                                .justify_center()
                                .size(px(20.))
                                // One on every line would be all there is to see.
                                .invisible()
                                .group_hover("shortcut", |s| s.visible())
                                .rounded(theme::round(5.))
                                .child(symbol("xmark", 9., t.soft))
                                .tooltip(tip(tr("Clear shortcut")))
                                .on_click(
                                    cx.listener(move |app, _, _, cx| app.clear_shortcut(cmd, cx)),
                                )
                                .highlight(rgba(0), t.pressed, false),
                        )
                    })
                    .child(recorder),
            )
    }
}
