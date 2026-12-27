//! Going to a file by typing its name, without a field to type in. What was
//! typed shows for as long as another letter would add to it.
use super::*;
use found_core::name::{fold, fold_char};
use std::{ops::Range, time::Duration};

/// Long enough to look at the keys, short enough to begin again without Esc.
const WAIT: Duration = Duration::from_millis(1600);

#[derive(Default)]
pub struct Typed {
    /// As it was typed, and without case and accents.
    text: String,
    folded: String,
    /// How good the best match is; only those as good count.
    rank: Option<Rank>,
    hits: usize,
    /// In which folder it was typed; in another one it begins anew.
    place: PathBuf,
    _gone: Option<Task<()>>,
}
impl Typed {
    fn matches(&self, rows: &[Entry]) -> HashSet<PathBuf> {
        let mut room = Room::default();
        let mut fits = |e: &&Entry| {
            let place = find(&e.name, &self.folded, &mut room).map(|f| f.0);
            place.is_some() && place == self.rank
        };
        let hits = rows.iter().filter(|e| fits(e));
        hits.map(|e| e.path.clone()).collect()
    }
}
/// Where in a name the letters are, the better places first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Rank {
    Start,
    Word,
    Inside,
}
/// Room to fold a name in, used again for the next: a folder can have many.
#[derive(Default)]
struct Room {
    folded: String,
    /// Folding can change how long a letter is, so each keeps where it was.
    from: Vec<usize>,
}
/// The best place of `typed`, which is folded, in a name.
fn find(name: &str, typed: &str, room: &mut Room) -> Option<(Rank, Range<usize>)> {
    let Room { folded, from } = room;
    folded.clear();
    from.clear();
    for (at, c) in name.char_indices() {
        fold_char(c, folded);
        from.resize(folded.len(), at)
    }
    let mut best = None;
    for (at, _) in folded.match_indices(typed) {
        let start = from[at];
        // An accent of its own goes with the letter before it.
        let last = from[at + typed.len() - 1];
        let end = name[last..].chars().next().map_or(0, char::len_utf8) + last;
        let before = name[..start].chars().next_back();
        let this = name[start..].chars().next();
        let rank = match before {
            None => return Some((Rank::Start, start..end)),
            Some(b) if !b.is_alphanumeric() => Rank::Word,
            // "FileView" has two words.
            Some(b) if b.is_lowercase() && this.is_some_and(char::is_uppercase) => Rank::Word,
            _ => Rank::Inside,
        };
        if best.as_ref().is_none_or(|(known, _)| rank < *known) {
            best = Some((rank, start..end))
        }
    }
    best
}
/// The first of the best, how good it is and how many are as good.
fn best(rows: &[Entry], typed: &str) -> Option<(usize, Rank, usize)> {
    let mut best: Option<(usize, Rank, usize)> = None;
    let mut room = Room::default();
    for (i, e) in rows.iter().enumerate() {
        let Some((rank, _)) = find(&e.name, typed, &mut room) else {
            continue;
        };
        match &mut best {
            Some((_, known, _)) if rank > *known => {}
            Some((_, known, n)) if rank == *known => *n += 1,
            _ => best = Some((i, rank, 1)),
        }
    }
    best
}
const HINT_HEIGHT: f32 = 28.;
const INSET: f32 = 12.;
/// A match just below the viewport will scroll to its bottom edge.
fn hint_above(row: usize, height: f32, offset: f32, viewport: f32) -> bool {
    let bottom = (row + 1) as f32 * height + offset;
    bottom > viewport - INSET - HINT_HEIGHT - 4.
}

impl Browser {
    /// Not in another folder than where it was typed.
    pub fn is_typing(&self) -> bool {
        !self.typed.text.is_empty() && self.typed.place == self.pane().path()
    }
    #[cfg(feature = "snapshots")]
    pub fn typed_text(&self) -> &str {
        &self.typed.text
    }
    pub fn end_typing(&mut self) {
        self.typed = Typed::default()
    }
    /// A space belongs to the name only if there is one that goes on like it.
    pub fn wants_space(&self) -> bool {
        let typed = format!("{} ", self.typed.folded);
        self.is_typing() && best(&self.pane().rows, &typed).is_some()
    }
    /// One more letter, or one less.
    pub fn type_name(&mut self, letter: Option<&str>, cx: &mut Cx) {
        let typed = std::mem::take(&mut self.typed);
        let place = self.pane().path().to_owned();
        let mut text = if typed.place == place {
            typed.text
        } else {
            String::new()
        };
        match letter {
            Some(letter) => text.push_str(letter),
            None => drop(text.pop()),
        }
        let folded = fold(&text);
        if folded.is_empty() {
            return cx.notify();
        }
        let p = self.current();
        let found = best(&p.rows, &folded);
        if let Some((i, ..)) = found {
            p.select(i, Modifiers::default());
            p.by_keys = true
        }
        let gone = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WAIT).await;
            this.update(cx, |app, cx| {
                app.typed = Typed::default();
                cx.notify()
            })
            .ok();
        });
        self.typed = Typed {
            text,
            folded,
            rank: found.map(|f| f.1),
            hits: found.map_or(0, |f| f.2),
            place,
            _gone: Some(gone),
        };
        self.follow(cx);
        cx.notify()
    }
    /// All the files that match what is being typed, which can be none.
    pub fn typed_paths(&self) -> Option<HashSet<PathBuf>> {
        self.is_typing()
            .then(|| self.typed.matches(&self.pane().rows))
    }
    /// Which part of a name to mark as what was typed.
    pub(super) fn typed_part(&self, i: usize, name: &str) -> Option<Range<usize>> {
        let rank = self
            .typed
            .rank
            .filter(|_| self.active == i && self.is_typing())?;
        let (this, part) = find(name, &self.typed.folded, &mut Room::default())?;
        (this == rank).then_some(part)
    }
    /// What was typed so far, small, over the files.
    pub(super) fn typed_view(&self, i: usize) -> Option<AnyElement> {
        if self.active != i || !self.is_typing() {
            return None;
        }
        let t = look();
        let (n, text) = (self.typed.hits, self.typed.text.clone());
        let found = match n {
            0 => tr("No match"),
            1 => tr("1 match"),
            n => locale::trf("%d matches", &[&n]),
        };
        let pane = self.pane();
        let above = pane.cursor.is_some_and(|index| {
            let scroll = pane.scroll.0.borrow();
            let Some(size) = scroll.last_item_size else {
                return false;
            };
            let cols = pane.columns.max(1);
            let rows = pane.rows.len().div_ceil(cols).max(1);
            hint_above(
                index / cols,
                f32::from(size.contents.height) / rows as f32,
                scroll.base_handle.offset().y.into(),
                size.item.height.into(),
            )
        });
        let keys = (n > 1 && pane.room() >= bar::NARROW)
            .then(|| menu::shortcut("Select All", &self.settings.shortcuts))
            .filter(|keys| !keys.is_empty());
        let pill = row()
            .id("typed")
            .role(Role::Status)
            .aria_label(format!("{text}, {found}"))
            .h(px(HINT_HEIGHT))
            .max_w_full()
            .min_w_0()
            .overflow_hidden()
            .px(px(12.))
            .gap(px(10.))
            .rounded(theme::round(14.))
            .bg(t.panel)
            .border_1()
            .border_color(t.line)
            .font_family(t.theme.details)
            .text_size(px(12.))
            .text_color(t.soft)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.ink)
                    .child(text),
            )
            .when(pane.room() >= 200. || n == 0, |d| {
                d.child(div().flex_shrink_0().child(found))
            })
            .children(keys.map(|keys| {
                let words = locale::trf("%@ selects them", &[&keys]);
                div().flex_shrink_0().child(words)
            }));
        Some(
            row()
                .absolute()
                .left(px(12.))
                .right(px(12.))
                .when_else(above, |d| d.top(px(INSET)), |d| d.bottom(px(INSET)))
                .justify_center()
                .child(pill)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn part<'a>(name: &'a str, typed: &str) -> Option<(Rank, &'a str)> {
        find(name, &fold(typed), &mut Room::default()).map(|(rank, part)| (rank, &name[part]))
    }
    #[::core::prelude::v1::test]
    fn the_hint_leaves_the_matching_name_in_view() {
        assert!(!hint_above(0, 28., 0., 224.));
        assert!(hint_above(7, 28., 0., 224.));
        assert!(hint_above(14, 28., 0., 224.));
        assert!(!hint_above(14, 28., -392., 224.));
        assert!(hint_above(1, 140., 0., 256.));
    }
    #[::core::prelude::v1::test]
    fn the_start_of_a_word_is_better_than_its_middle() {
        assert_eq!(part("README.md", "read"), Some((Rank::Start, "READ")));
        assert_eq!(part("my-list.txt", "list"), Some((Rank::Word, "list")));
        assert_eq!(part("FileView.rs", "view"), Some((Rank::Word, "View")));
        assert_eq!(part("Cargo.lock", ".lo"), Some((Rank::Inside, ".lo")));
        assert_eq!(part("tomato_to", "to"), Some((Rank::Start, "to")));
        assert_eq!(part("auto_to", "to"), Some((Rank::Word, "to")));
        assert_eq!(part("one", "two"), None);
    }
    #[::core::prelude::v1::test]
    fn no_match_chooses_nothing() {
        let dir = std::env::temp_dir().join(format!("found-none-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["one.txt", "two.txt"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let order = settings::Options::default().order();
        let rows = found_core::listing::list(&dir, true, order).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let typed = |text: &str| Typed {
            folded: text.into(),
            rank: best(&rows, text).map(|f| f.1),
            ..Default::default()
        };
        assert_eq!(typed("tw").matches(&rows).len(), 1);
        assert!(typed("zq").matches(&rows).is_empty());
    }
    #[::core::prelude::v1::test]
    fn accents_don_t_have_to_be_typed() {
        assert_eq!(part("Résumé.pdf", "resume"), Some((Rank::Start, "Résumé")));
        // The same name as some disks give it, with the accents apart.
        let apart = "Re\u{301}sume\u{301}.pdf";
        assert_eq!(part(apart, "sum").unwrap().1, "sum");
        assert!(part(apart, "resume").is_some());
        assert_eq!(part("İstanbul", "stan").unwrap().1, "stan");
    }
    #[::core::prelude::v1::test]
    fn only_the_best_matches_count() {
        let dir = std::env::temp_dir().join(format!("found-typed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["also.txt", "base.txt", "so long.txt", "Sofa.txt"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let order = settings::Options::default().order();
        let rows = listing::list(&dir, true, order).unwrap();
        let (i, rank, n) = best(&rows, "so").unwrap();
        assert_eq!(
            (rows[i].name.as_str(), rank, n),
            ("so long.txt", Rank::Start, 2)
        );
        assert_eq!(best(&rows, "so l").unwrap().2, 1);
        assert_eq!(best(&rows, "lso").unwrap().1, Rank::Inside);
        assert_eq!(best(&rows, ".txt").unwrap().2, 4);
        assert!(best(&rows, "zebra").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
