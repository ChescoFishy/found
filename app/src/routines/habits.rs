//! What is remembered of the files someone moves by hand, and what there is to
//! see in it. Names, two folders and a time, a few of them and not for long.
use super::{
    now,
    pattern::{self, Pattern},
};
use crate::load::Moves;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The moves that are kept, for how many seconds, and how many names of each.
/// Whoever moves more at once is tidying up, which is no habit.
const MOST: usize = 40;
pub const AGE: u64 = 30 * 24 * 60 * 60;
pub const NAMES: usize = 40;
/// So many moves make a habit.
const TIMES: usize = 3;

/// Files that went from one folder to another at once.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Move {
    pub at: u64,
    pub from: PathBuf,
    pub to: PathBuf,
    pub names: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Habits(pub Vec<Move>);
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub pattern: String,
    pub from: PathBuf,
    pub to: PathBuf,
    /// What it asks for of the name; see `pattern::Read`.
    pub weight: usize,
    /// How many files the moves behind it were about.
    pub files: usize,
}
impl Suggestion {
    /// So many files it would take too can be lying there already. Someone left
    /// those, so with more of them this is not what they want.
    pub fn may_leave(&self) -> usize {
        if self.weight == 0 {
            1
        } else {
            self.files.max(3)
        }
    }
}
impl Habits {
    pub fn add(&mut self, new: Move) {
        self.0.push(new);
        self.prune();
    }
    pub fn needs_prune(&self, now: u64) -> bool {
        self.0.len() > MOST || self.0.iter().any(|m| m.at > now || now - m.at >= AGE)
    }
    pub fn prune(&mut self) -> bool {
        let now = now();
        let before = self.0.len();
        self.0.retain(|m| m.at <= now && now - m.at < AGE);
        let extra = self.0.len().saturating_sub(MOST);
        self.0.drain(..extra);
        self.0.len() != before
    }
    /// One file came back, so it never went. False if nobody knew it had.
    pub fn forget(&mut self, from: &Path, to: &Path, name: &str) -> bool {
        let last = self
            .0
            .iter()
            .rposition(|m| m.from == from && m.to == to && m.names.iter().any(|n| n == name));
        if let Some(i) = last {
            self.0[i].names.retain(|n| n != name);
            if self.0[i].names.is_empty() {
                self.0.remove(i);
            }
        }
        last.is_some()
    }
    /// Whether there are still enough moves behind a suggestion.
    pub fn support(&self, what: &Suggestion) -> bool {
        let pattern = Pattern::new(&what.pattern);
        let same = |m: &&Move| m.from == what.from && m.to == what.to;
        let fits = |m: &&Move| m.names.iter().all(|n| pattern.matches(n));
        self.0.iter().filter(same).filter(fits).count() >= TIMES
    }
    /// It was settled what happens with these, one way or the other.
    pub fn settle(&mut self, from: &Path, to: &Path, pattern: &Pattern) {
        self.0
            .retain(|m| m.from != from || m.to != to || !m.names.iter().all(|n| pattern.matches(n)))
    }
    pub fn moved(&mut self, moves: &Moves) -> bool {
        let mut changed = false;
        for m in &mut self.0 {
            for path in [&mut m.from, &mut m.to] {
                if let Some(now) = moves.place(path) {
                    *path = now;
                    changed = true;
                }
            }
        }
        changed
    }
    /// What the last move and two before it have in common, the best first.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn suggest(&self) -> Vec<Suggestion> {
        let Some(last_idx) = self.0.len().checked_sub(1) else {
            return vec![];
        };
        self.suggest_at(last_idx)
    }
    /// What the move at `index` and two before it have in common, the best first.
    pub fn suggest_at(&self, index: usize) -> Vec<Suggestion> {
        let Some(last) = self.0.get(index) else {
            return vec![];
        };
        let before = &self.0[..index];
        fn parse_move(m: &Move) -> (Vec<pattern::ParsedName<'_>>, Vec<String>) {
            let names: Vec<_> = m.names.iter().map(|n| pattern::ParsedName::new(n)).collect();
            let mut ends = Vec::new();
            for p in &names {
                if !ends.contains(&p.end) {
                    ends.push(p.end.clone());
                }
            }
            (names, ends)
        }
        let (last_names, last_ends) = parse_move(last);
        if !pattern::ends_compatible(&last_ends) {
            return vec![];
        }
        let extend_ends = |base: &[String], extra: &[String]| -> Option<Vec<String>> {
            let mut ends = base.to_vec();
            for e in extra {
                if !ends.contains(e) {
                    ends.push(e.clone());
                }
            }
            pattern::ends_compatible(&ends).then_some(ends)
        };
        let alike = |m: &&Move| m.from == last.from && m.to == last.to;
        // Pre-parse and filter out any move whose extensions alone are
        // incompatible with `last` (adding a third move can never make them compatible).
        let before: Vec<_> = before
            .iter()
            .rev()
            .filter(alike)
            .filter_map(|m| {
                let (names, ends) = parse_move(m);
                let with_last = extend_ends(&last_ends, &ends)?;
                Some((names, ends, with_last))
            })
            .collect();
        let mut best: Vec<pattern::Read> = vec![];
        let mut scratch: Vec<&pattern::ParsedName<'_>> = Vec::new();
        for (i, (one_names, _, pair_ends)) in before.iter().enumerate() {
            for (two_names, two_ends, _) in &before[i + 1..] {
                let Some(triple_ends) = extend_ends(pair_ends, two_ends) else {
                    continue;
                };
                scratch.clear();
                scratch.extend(last_names.iter());
                scratch.extend(one_names.iter());
                scratch.extend(two_names.iter());
                let found = pattern::read_parsed(&scratch, Some(&triple_ends));
                let weight = |all: &[pattern::Read]| all.first().map(|r| r.weight);
                if weight(&found) > weight(&best) {
                    best = found
                }
            }
        }
        best.into_iter()
            .filter_map(|read| {
                let pattern = Pattern::new(&read.text);
                let has = |m: &Move| m.names.iter().filter(|n| pattern.matches(n)).count();
                // The same files also go somewhere else.
                let here = self.0.iter().filter(|m| m.from == last.from);
                if here.clone().any(|m| m.to != last.to && has(m) > 0) {
                    return None;
                }
                let whole = here.filter(|m| has(m) == m.names.len());
                let (times, files) = whole.fold((0, 0), |(t, f), m| (t + 1, f + has(m)));
                (times >= TIMES).then(|| Suggestion {
                    pattern: read.text,
                    from: last.from.clone(),
                    to: last.to.clone(),
                    weight: read.weight,
                    files,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn habits(moves: &[(&str, &str, &[&str])]) -> Habits {
        let mut all = Habits::default();
        for (from, to, names) in moves {
            all.add(Move {
                at: now(),
                from: from.into(),
                to: to.into(),
                names: names.iter().map(|n| n.to_string()).collect(),
            })
        }
        all
    }
    fn seen(all: &Habits) -> Option<String> {
        all.suggest().into_iter().next().map(|s| s.pattern)
    }
    #[::core::prelude::v1::test]
    fn it_takes_three_moves_and_not_three_files() {
        let mut all = habits(&[
            (
                "/d",
                "/i",
                &["invoice-1.pdf", "invoice-2.pdf", "invoice-3.pdf"],
            ),
            ("/d", "/i", &["invoice-4.pdf"]),
        ]);
        assert_eq!(seen(&all), None);
        // Neither to another place nor from one.
        for (from, to) in [("/d", "/other"), ("/other", "/i")] {
            let mut all = all.clone();
            all.add(habits(&[(from, to, &["invoice-5.pdf"])]).0.remove(0));
            assert_eq!(seen(&all), None);
        }
        all.add(habits(&[("/d", "/i", &["invoice-5.pdf"])]).0.remove(0));
        assert_eq!(seen(&all).as_deref(), Some("invoice-*.pdf"));
        assert_eq!(all.suggest()[0].files, 5);
    }
    #[::core::prelude::v1::test]
    fn what_was_undone_does_not_count() {
        let mut all = habits(&[
            ("/d", "/i", &["invoice-1.pdf"]),
            ("/d", "/i", &["invoice-2.pdf", "invoice-3.pdf"]),
            ("/d", "/i", &["invoice-4.pdf"]),
        ]);
        let what = all.suggest().remove(0);
        // Something else in between changes nothing.
        all.add(habits(&[("/x", "/y", &["a.txt"])]).0.remove(0));
        assert!(all.support(&what));
        all.0.pop();
        all.forget("/d".as_ref(), "/i".as_ref(), "invoice-2.pdf");
        assert_eq!(all.0.len(), 3);
        all.forget("/d".as_ref(), "/i".as_ref(), "invoice-3.pdf");
        assert_eq!((all.0.len(), seen(&all)), (2, None));
        assert!(!all.support(&what));
    }
    #[::core::prelude::v1::test]
    fn other_moves_in_between_don_t_hide_a_habit() {
        let all = habits(&[
            ("/d", "/i", &["invoice-1.pdf"]),
            ("/d", "/i", &["holiday.png"]),
            ("/d", "/i", &["invoice-2.pdf"]),
            ("/x", "/y", &["invoice-9.pdf"]),
            ("/d", "/i", &["scan.pdf"]),
            ("/d", "/i", &["invoice-3.pdf"]),
        ]);
        assert_eq!(seen(&all).as_deref(), Some("invoice-*.pdf"));
        // All of a move has to fit, not only some of it.
        let mixed = habits(&[
            ("/d", "/i", &["invoice-1.pdf", "holiday.png"]),
            ("/d", "/i", &["invoice-2.pdf"]),
            ("/d", "/i", &["invoice-3.pdf"]),
        ]);
        assert_eq!(seen(&mixed), None);
    }
    #[::core::prelude::v1::test]
    fn files_that_go_to_two_places_are_no_habit() {
        let all = habits(&[
            ("/d", "/i", &["invoice-1.pdf"]),
            ("/d", "/taxes", &["invoice-2.pdf"]),
            ("/d", "/i", &["invoice-3.pdf"]),
            ("/d", "/i", &["invoice-4.pdf"]),
        ]);
        assert_eq!(seen(&all), None);
    }
    #[::core::prelude::v1::test]
    fn little_is_kept_and_not_for_long() {
        let mut all = Habits::default();
        for i in 0..100 {
            all.add(habits(&[("/d", "/i", &[&format!("{i}.pdf")])]).0.remove(0))
        }
        assert_eq!(all.0.len(), MOST);
        assert_eq!(all.0.last().unwrap().names, ["99.pdf"]);
        all.0[0].at = now() - AGE;
        // From a clock that was wrong.
        all.0[1].at = now() + 1000;
        all.prune();
        assert_eq!(all.0.len(), MOST - 2);
    }
    #[::core::prelude::v1::test]
    fn moves_go_with_their_folders() {
        let mut all = habits(&[("/a/d", "/i", &["1.pdf"])]);
        all.moved(&Moves::new(&vec![("/a".into(), "/b".into())], vec![]));
        assert_eq!(all.0[0].from, Path::new("/b/d"));
        all.settle("/b/d".as_ref(), "/i".as_ref(), &Pattern::new("*.pdf"));
        assert!(all.0.is_empty());
    }
}
