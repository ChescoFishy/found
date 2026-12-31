//! The keyboard in the panel.
use super::*;

/// Letters that come sooner than this after another belong to one name.
const PAUSE: Duration = Duration::from_millis(900);

impl Browser {
    pub fn bar_key(&mut self, k: &Keystroke, w: &mut Window, cx: &mut Cx) {
        let m = k.modifiers;
        let key = k.key.as_str();
        if !self.panel.is_empty() {
            return self.panel_key(k, w, cx);
        }
        if key != "space" && k.key_char.is_none()
            || self
                .bar
                .typed
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() >= PAUSE)
        {
            self.bar.typed = None
        }
        let shelf = self.bar.part == Part::Shelf;
        match key {
            "escape" if platform::previewing() => platform::end_preview(),
            "escape" => close(cx),
            "tab" if !m.platform && !m.control && !m.alt => {
                let other = if shelf { Part::Folders } else { Part::Shelf };
                self.bar_show(other, cx)
            }
            "up" | "down" | "home" | "end" | "pageup" | "pagedown" if !m.platform => {
                let by = match key {
                    "up" => -1,
                    "down" => 1,
                    "pageup" => -8,
                    "pagedown" => 8,
                    "home" => -isize::from(i16::MAX) * 4096,
                    _ => isize::from(i16::MAX) * 4096,
                };
                if shelf {
                    self.bar_shelf_step(by)
                } else {
                    self.bar.tree.step(by);
                    self.bar_reveal()
                }
                self.bar_look_on(cx);
                cx.notify()
            }
            _ if shelf => self.bar_shelf_key(key, m, cx),
            "backspace" if !m.modified() => self.bar_back(cx),
            "enter" if !m.control && !m.alt => self.bar_act(m.platform, cx),
            "right" if !m.modified() => {
                let Some(i) = self.bar.tree.cursor else {
                    return;
                };
                let row = &self.bar.tree.rows[i];
                if row.is_folder() && !self.bar.tree.is_open(row) {
                    self.bar_turn(i, cx)
                }
            }
            "left" if !m.modified() => {
                let tree = &mut self.bar.tree;
                match tree.cursor {
                    Some(i) if tree.is_open(&tree.rows[i]) => self.bar_turn(i, cx),
                    // From inside a folder that is open, out to the folder.
                    Some(i) if tree.above(i).is_some() => {
                        tree.cursor = tree.above(i);
                        self.bar_reveal();
                        self.bar_look_on(cx);
                        cx.notify()
                    }
                    _ => self.bar_back(cx),
                }
            }
            "space" if !m.modified() && self.bar.typed.is_none() => self.bar_look(cx),
            _ if m.platform || m.control => {}
            _ => self.bar_type(k, cx),
        }
    }
    fn bar_act(&mut self, in_found: bool, cx: &mut Cx) {
        if let Some(i) = self.bar.tree.cursor {
            self.bar_open(i, in_found, cx)
        }
    }
    fn bar_open_chosen(&mut self, in_found: bool, cx: &mut Cx) {
        if self.bar.part == Part::Shelf {
            let shelf = &cx.global::<session::Shelf>().0;
            let Some((path, is_dir)) = self.bar.shelf_cursor.and_then(|i| shelf.get(i)).cloned()
            else {
                return;
            };
            if in_found {
                if let Some(dir) = path.parent().map(Path::to_owned) {
                    ui::show_in_found(dir, Some(path), cx)
                }
            } else {
                self.bar_open_shelved(path, is_dir, cx)
            }
        } else {
            self.bar_act(in_found, cx)
        }
    }
    fn bar_shelf_key(&mut self, key: &str, m: Modifiers, cx: &mut Cx) {
        let shelf = &cx.global::<session::Shelf>().0;
        let Some((path, is_dir)) = self.bar.shelf_cursor.and_then(|i| shelf.get(i)).cloned() else {
            return;
        };
        match key {
            "enter" if !m.control && !m.alt => {
                if m.platform {
                    if let Some(dir) = path.parent().map(Path::to_owned) {
                        ui::show_in_found(dir, Some(path), cx)
                    }
                } else {
                    self.bar_open_shelved(path, is_dir, cx)
                }
            }
            "space" if !m.modified() => self.bar_look(cx),
            // It only leaves the shelf, so nothing asks.
            "backspace" | "delete" => self.bar_take_off(&path, cx),
            _ => {}
        }
    }
    fn bar_shelf_step(&mut self, by: isize) {
        let n = self.shelf as isize;
        if n == 0 {
            return;
        }
        let to = match self.bar.shelf_cursor {
            Some(i) => i as isize + by,
            None if by > 0 => 0,
            None => n - 1,
        };
        let to = to.clamp(0, n - 1) as usize;
        self.bar.shelf_cursor = Some(to);
        self.bar
            .shelf_scroll
            .scroll_to_item(to, ScrollStrategy::Nearest)
    }
    fn bar_look(&mut self, cx: &mut Cx) {
        if platform::previewing() {
            platform::end_preview()
        } else if let Some(path) = self.bar_chosen(cx) {
            self.look_at(vec![path], cx)
        }
    }
    /// The one the keyboard is on.
    fn bar_chosen(&self, cx: &App) -> Option<PathBuf> {
        match self.bar.part {
            Part::Shelf => {
                let shelf = &cx.global::<session::Shelf>().0;
                Some(shelf.get(self.bar.shelf_cursor?)?.0.clone())
            }
            Part::Folders => {
                let row = self.bar.tree.rows.get(self.bar.tree.cursor?)?;
                row.path().map(Path::to_owned)
            }
        }
    }
    /// While Quick Look is open it goes along with the keyboard.
    fn bar_look_on(&mut self, cx: &mut Cx) {
        if platform::previewing()
            && let Some(path) = self.bar_chosen(cx)
        {
            self.look_at(vec![path], cx)
        }
    }
    /// Letters go to the next name that begins with them.
    fn bar_type(&mut self, k: &Keystroke, cx: &mut Cx) {
        let Some(letter) = k
            .key_char
            .as_deref()
            .filter(|c| !c.chars().any(char::is_control))
        else {
            return;
        };
        let now = Instant::now();
        let before = self.bar.typed.take();
        let mut text = before
            .filter(|(_, at)| now.duration_since(*at) < PAUSE)
            .map_or(String::new(), |(text, _)| text);
        // The same letter again goes on to the next one.
        if text != letter {
            text.push_str(letter)
        }
        let found = self.bar.tree.named(&text, |row| match row {
            tree::Row::Pin(path) => self.pin_title(path),
            row => row.path().map(name).unwrap_or_default(),
        });
        self.bar.typed = Some((text, now));
        if let Some(i) = found {
            self.bar.tree.cursor = Some(i);
            self.bar_reveal();
            self.bar_look_on(cx);
            cx.notify()
        }
    }
    /// What of the menus means something here. Much of what windows of settings
    /// can do would turn the panel into one of those.
    pub fn bar_can(&self, cmd: &str) -> bool {
        let (bar, folders) = (&self.bar, self.bar.part == Part::Folders);
        let chosen = if folders {
            bar.tree.cursor
        } else {
            bar.shelf_cursor
        };
        match cmd {
            "Undo" => self.undoable.0,
            "Redo" => self.undoable.1,
            "Back" | "Enclosing Folder" => folders && bar.tree.can_go_back(),
            "Open" | "Open Selection" => chosen.is_some(),
            "Quick Look" => chosen.is_some() || platform::previewing(),
            "Clear Shelf" => self.shelf > 0,
            "Minimize" => false,
            "About Found" | "Settings…" | "New Window" | "Close" => true,
            "System" | "Light" | "Dark" => true,
            _ => menu::leaves(cmd) || theme::index(cmd).is_some(),
        }
    }
    /// Commands of the menus, while the panel has the keyboard.
    pub fn run_in_bar(&mut self, cmd: &'static str, w: &mut Window, cx: &mut Cx) {
        if self.panel == "Confirm" && !menu::leaves(cmd) {
            match cmd {
                "Keep Both" | "Merge" | "Replace" | "Skip" | "Delete Permanently" => {
                    self.answer(cmd, cx);
                    w.focus(&self.focus, cx)
                }
                "Cancel" | "Dismiss" => self.dismiss(w, cx),
                _ => {}
            }
            return cx.notify();
        }
        match cmd {
            "Close" => close(cx),
            "Undo" | "Redo" => self.undo(cmd == "Redo", cx),
            "Back" | "Enclosing Folder" => self.bar_back(cx),
            "Open" => self.bar_open_chosen(false, cx),
            "Quick Look" => self.bar_look(cx),
            "Clear Shelf" => self.bar_clear_shelf(cx),
            "Dismiss" | "Cancel" => self.dismiss(w, cx),
            "Settings" => {
                close(cx);
                cx.defer(|cx| settings("General", cx))
            }
            "About Found" => {
                close(cx);
                cx.defer(|cx| settings(settings::about::PAGE, cx))
            }
            "New Window" => {
                close(cx);
                cx.defer(|cx| {
                    let start = cx.global::<Settings>().first_folder();
                    launch(Tabs::new(start), cx)
                })
            }
            _ if self.bar_can(cmd) => return self.run_in_settings(cmd, w, cx),
            _ => {}
        }
        cx.notify()
    }
}
