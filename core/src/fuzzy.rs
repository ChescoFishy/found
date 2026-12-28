//! Accent-insensitive fuzzy matching, highlight positions and frecency ranking
//! for the command palette.

use std::ops::Range;

use crate::name;

/// One ranked match returned by [`rank`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyMatch {
    /// Index into the original candidates slice.
    pub index: usize,
    /// Higher is better.
    pub score: i32,
    /// Sorted, deduplicated UTF-8 byte offsets of each matched character in the
    /// original candidate string (ready for highlighting, including accented or
    /// NFD decomposed letters).
    pub positions: Vec<u32>,
}

/// Reusable working buffers so ranking thousands of candidates does not
/// allocate per candidate.
#[derive(Default)]
struct Scratch {
    chars: Vec<char>,
    offsets: Vec<u32>,
    is_upper: Vec<bool>,
    tmp: String,
    bonus: Vec<i32>,
    bonus_ready: bool,
    prev_match: Vec<i32>,
    cur_match: Vec<i32>,
    back: Vec<u16>,
    best_score: Vec<i32>,
    best_idx: Vec<u16>,
    next_best_score: Vec<i32>,
    next_best_idx: Vec<u16>,
}

/// Pre-parsed query reused across all candidates in a single `rank` call.
struct PreparedQuery {
    words: Vec<Vec<char>>,
    /// ASCII-only byte form of `words` for zero-allocation rejection on ASCII candidates.
    ascii_words: Option<Vec<Vec<u8>>>,
    full_query: Option<Vec<char>>,
}

impl PreparedQuery {
    fn parse(trimmed: &str) -> Self {
        let words: Vec<Vec<char>> = trimmed
            .split_whitespace()
            .map(|w| name::fold(w).chars().collect::<Vec<_>>())
            .filter(|w| !w.is_empty())
            .collect();
        let all_ascii = words.iter().all(|w| w.iter().all(|c| c.is_ascii()));
        let ascii_words = if all_ascii {
            Some(words.iter().map(|w| w.iter().map(|&c| c as u8).collect()).collect())
        } else {
            None
        };
        let full_query = if words.len() > 1 {
            let mut full = Vec::new();
            for (i, word) in words.iter().enumerate() {
                if i > 0 {
                    full.push(' ');
                }
                full.extend_from_slice(word);
            }
            Some(full)
        } else {
            None
        };
        Self { words, ascii_words, full_query }
    }
}

/// Fold `text` into lowercase accent-stripped characters, remembering the UTF-8
/// byte offset in `text` of the base character that produced each folded char.
fn fold_with_offsets_into(text: &str, s: &mut Scratch) {
    s.chars.clear();
    s.offsets.clear();
    s.is_upper.clear();
    s.bonus_ready = false;
    if text.is_ascii() {
        let bytes = text.as_bytes();
        s.chars.reserve(bytes.len());
        s.offsets.reserve(bytes.len());
        s.is_upper.reserve(bytes.len());
        for (i, &b) in bytes.iter().enumerate() {
            s.chars.push(b.to_ascii_lowercase() as char);
            s.offsets.push(i as u32);
            s.is_upper.push(b.is_ascii_uppercase());
        }
        return;
    }

    s.chars.reserve(text.len());
    s.offsets.reserve(text.len());
    s.is_upper.reserve(text.len());
    for (byte_idx, c) in text.char_indices() {
        s.tmp.clear();
        name::fold_char(c, &mut s.tmp);
        let upper = c.is_uppercase();
        for fc in s.tmp.chars() {
            s.chars.push(fc);
            s.offsets.push(byte_idx as u32);
            s.is_upper.push(upper);
        }
    }
}

#[inline]
fn is_separator(c: char) -> bool {
    matches!(c, '/' | ' ' | '-' | '_' | '.' | ':' | '›' | '\\')
}

/// Fast O(N) subsequence check before paying for DP alignment.
#[inline]
fn is_subsequence(query: &[char], cand: &[char]) -> bool {
    let mut qi = 0;
    for &c in cand {
        if c == query[qi] {
            qi += 1;
            if qi == query.len() {
                return true;
            }
        }
    }
    false
}

/// Zero-allocation ASCII subsequence filter before folding a candidate.
#[inline]
fn is_ascii_subsequence(query_lower: &[u8], cand_ascii: &[u8]) -> bool {
    if query_lower.len() > cand_ascii.len() {
        return false;
    }
    let mut qi = 0;
    for &b in cand_ascii {
        if b.to_ascii_lowercase() == query_lower[qi] {
            qi += 1;
            if qi == query_lower.len() {
                return true;
            }
        }
    }
    false
}

/// Score and align a single query token against folded candidate characters.
/// Uses exact dynamic programming for normal lengths so word-boundary and
/// consecutive runs always win over scattered earlier matches.
fn match_token(query: &[char], s: &mut Scratch) -> Option<(i32, Vec<u32>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    let qn = query.len();
    let cn = s.chars.len();
    if qn > cn || !is_subsequence(query, &s.chars) {
        return None;
    }

    // Precompute per-position word-boundary bonus once per candidate.
    if !s.bonus_ready {
        s.bonus.clear();
        s.bonus.resize(cn, 0);
        for i in 0..cn {
            if i == 0 {
                s.bonus[i] = 24;
            } else if s.chars[i - 1] == '/' {
                s.bonus[i] = 28;
            } else if is_separator(s.chars[i - 1]) {
                s.bonus[i] = 20;
            } else if s.is_upper[i] && !s.is_upper[i - 1] {
                s.bonus[i] = 14;
            }
        }
        s.bonus_ready = true;
    }

    // Fallback to greedy alignment only for extraordinarily long strings.
    if qn > 64 || cn > 256 {
        let mut qi = 0;
        let mut score = 0i32;
        let mut prev: Option<usize> = None;
        let mut matched = Vec::with_capacity(qn);
        for i in 0..cn {
            if s.chars[i] == query[qi] {
                score += 16 + s.bonus[i];
                if prev == Some(i.wrapping_sub(1)) {
                    score += 18;
                }
                prev = Some(i);
                let off = s.offsets[i];
                if matched.last().copied() != Some(off) {
                    matched.push(off);
                }
                qi += 1;
                if qi == qn {
                    break;
                }
            }
        }
        return Some((score - (cn as i32) / 4, matched));
    }

    const NEG_INF: i32 = i32::MIN / 4;
    // prev_match[ci] / cur_match[ci]: best score matching query[0..=qi] ending at cand[ci].
    // best_score[ci]: best score matching query[0..=qi-1] ending at <= ci.
    let needed = qn * cn;
    if s.back.len() < needed {
        s.back.resize(needed, 0);
    }
    s.prev_match.clear();
    s.prev_match.resize(cn, NEG_INF);
    s.cur_match.resize(cn, NEG_INF);
    s.best_score.clear();
    s.best_score.resize(cn, NEG_INF);
    s.best_idx.clear();
    s.best_idx.resize(cn, 0);
    s.next_best_score.resize(cn, NEG_INF);
    s.next_best_idx.resize(cn, 0);

    for (qi, &qch) in query.iter().enumerate() {
        let row = qi * cn;
        s.cur_match[..cn].fill(NEG_INF);
        s.next_best_score[..cn].fill(NEG_INF);
        s.next_best_idx[..cn].fill(0);

        for ci in qi..cn {
            if s.chars[ci] == qch {
                let char_score = 16 + s.bonus[ci];
                let (sc, prev_ci) = if qi == 0 {
                    // Prefer earlier start slightly.
                    (char_score - (ci as i32) / 2, 0u16)
                } else {
                    // Option 1: consecutive match right after ci - 1.
                    let consec = s.prev_match[ci - 1];
                    let consec_s = if consec > NEG_INF / 2 {
                        consec + char_score + 18
                    } else {
                        NEG_INF
                    };
                    // Option 2: best earlier match up to ci - 1 with a gap penalty.
                    // best_score[k] stores max_{p <= k} (prev_match[p] + p), so
                    // subtracting (ci - 1) yields exact max_{p <= ci - 1} (prev_match[p] - ((ci - 1) - p)).
                    let prev_adj = s.best_score[ci - 1];
                    let prev_p = s.best_idx[ci - 1];
                    let gap_s = if prev_adj > NEG_INF / 2 {
                        prev_adj - (ci - 1) as i32 + char_score - 3
                    } else {
                        NEG_INF
                    };
                    if consec_s >= gap_s {
                        (consec_s, (ci - 1) as u16)
                    } else {
                        (gap_s, prev_p)
                    }
                };
                s.cur_match[ci] = sc;
                s.back[row + ci] = prev_ci;
            }

            let cur = s.cur_match[ci];
            let cur_adj = if cur > NEG_INF / 2 { cur + ci as i32 } else { NEG_INF };
            if ci == qi || cur_adj >= s.next_best_score[ci - 1] {
                s.next_best_score[ci] = cur_adj;
                s.next_best_idx[ci] = ci as u16;
            } else {
                s.next_best_score[ci] = s.next_best_score[ci - 1];
                s.next_best_idx[ci] = s.next_best_idx[ci - 1];
            }
        }
        std::mem::swap(&mut s.prev_match, &mut s.cur_match);
        std::mem::swap(&mut s.best_score, &mut s.next_best_score);
        std::mem::swap(&mut s.best_idx, &mut s.next_best_idx);
    }

    let mut final_score = NEG_INF;
    let mut best_end = 0usize;
    for (ci, &sc) in s.prev_match[..cn].iter().enumerate().skip(qn - 1) {
        if sc >= final_score {
            final_score = sc;
            best_end = ci;
        }
    }
    if final_score <= NEG_INF / 2 {
        return None;
    }

    // Reconstruct optimal match positions directly in reverse; offsets are monotonic.
    let mut byte_positions = Vec::with_capacity(qn);
    let mut ci = best_end;
    let mut contiguous = true;
    let mut next_ci = 0usize;
    let mut first_ci = 0usize;
    for qi in (0..qn).rev() {
        if qi + 1 < qn && ci + 1 != next_ci {
            contiguous = false;
        }
        next_ci = ci;
        if qi == 0 {
            first_ci = ci;
        }
        let off = s.offsets[ci];
        if byte_positions.last().copied() != Some(off) {
            byte_positions.push(off);
        }
        if qi > 0 {
            ci = s.back[qi * cn + ci] as usize;
        }
    }
    byte_positions.reverse();

    let mut extra = -(cn as i32) / 4;
    if qn == cn && first_ci == 0 {
        extra += 100; // exact full match
    } else if first_ci == 0 && contiguous {
        extra += 30; // contiguous prefix match
    }

    Some((final_score + extra, byte_positions))
}

fn score_prepared(query: &PreparedQuery, candidate: &str, s: &mut Scratch) -> Option<(i32, Vec<u32>)> {
    if query.words.is_empty() {
        return Some((0, Vec::new()));
    }
    // Reject non-matching ASCII candidates without allocating or filling scratch buffers.
    if candidate.is_ascii() {
        if let Some(ref ascii_words) = query.ascii_words {
            let bytes = candidate.as_bytes();
            if !ascii_words.iter().all(|w| is_ascii_subsequence(w, bytes)) {
                return None;
            }
        }
    }
    fold_with_offsets_into(candidate, s);
    if s.chars.is_empty() {
        return None;
    }

    if query.words.len() == 1 {
        return match_token(&query.words[0], s);
    }

    // First try full folded query (preserving single spaces) for an exact/ordered bonus.
    let full_match = query.full_query.as_deref().and_then(|fq| match_token(fq, s));

    // Also match each word independently so out-of-order words match too.
    let mut total_score = 0i32;
    let mut all_positions = Vec::new();
    for word in &query.words {
        let (sc, pos) = match_token(word, s)?;
        total_score += sc;
        all_positions.extend(pos);
    }
    all_positions.sort_unstable();
    all_positions.dedup();

    if let Some((full_s, full_pos)) = full_match {
        // Ordered match gets a clear preference over unordered token matching.
        let boosted = full_s + 24;
        if boosted >= total_score {
            return Some((boosted, full_pos));
        }
    }
    Some((total_score, all_positions))
}

/// Match `query` against a single `candidate`. Supports both single-word fuzzy
/// queries ("nt" -> "New Tab") and multi-word queries in any order ("tab new"
/// -> "Open in New Tab"), preferring contiguous in-order matches when both apply.
pub fn score_one(query: &str, candidate: &str) -> Option<(i32, Vec<u32>)> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some((0, Vec::new()));
    }
    let prepared = PreparedQuery::parse(trimmed);
    let mut scratch = Scratch::default();
    score_prepared(&prepared, candidate, &mut scratch)
}

/// Rank `candidates` against `query`, adding `base_scores[i]` (e.g. frecency or
/// category priority) to each match. An empty query returns the top candidates
/// ordered by `base_scores`.
pub fn rank(
    query: &str,
    candidates: &[&str],
    base_scores: &[i32],
    max_results: usize,
) -> Vec<FuzzyMatch> {
    let trimmed = query.trim();
    let prepared = if trimmed.is_empty() { None } else { Some(PreparedQuery::parse(trimmed)) };
    let mut out = Vec::new();

    if prepared.as_ref().map_or(true, |p| p.words.is_empty()) {
        out.reserve(candidates.len());
        for (index, _) in candidates.iter().enumerate() {
            let base = base_scores.get(index).copied().unwrap_or(0);
            out.push(FuzzyMatch { index, score: base, positions: Vec::new() });
        }
    } else if let Some(prepared) = prepared {
        let mut scratch = Scratch::default();
        for (index, &cand) in candidates.iter().enumerate() {
            if let Some((match_score, positions)) = score_prepared(&prepared, cand, &mut scratch) {
                let base = base_scores.get(index).copied().unwrap_or(0);
                // Keep base_score as a gentle tie-breaker / boost without overwhelming
                // a much tighter text match.
                out.push(FuzzyMatch {
                    index,
                    score: match_score + base / 4,
                    positions,
                });
            }
        }
    }

    let cmp = |a: &FuzzyMatch, b: &FuzzyMatch| {
        b.score.cmp(&a.score).then_with(|| a.index.cmp(&b.index))
    };
    if max_results > 0 && out.len() > max_results {
        out.select_nth_unstable_by(max_results, cmp);
        out.truncate(max_results);
    }
    out.sort_unstable_by(cmp);
    out
}

/// Where each of these folded words is in `text`, as whole letters with their
/// accents: what a search that looks for words found in a name.
pub fn occurrences(text: &str, words: &[String]) -> Vec<Range<usize>> {
    let mut s = Scratch::default();
    fold_with_offsets_into(text, &mut s);
    let mut found: Vec<Range<usize>> = Vec::new();
    for word in words {
        let word: Vec<char> = word.chars().collect();
        if word.is_empty() {
            continue;
        }
        let mut at = 0;
        while at + word.len() <= s.chars.len() {
            at += 1;
            let hit = at - 1..at - 1 + word.len();
            if s.chars[hit.clone()] != word[..] {
                continue;
            }
            let last = s.offsets[hit.end - 1];
            // One letter can stand for two, as ß does.
            let next = s.offsets[hit.end..].iter().find(|o| **o > last);
            let end = next.map_or(text.len(), |o| *o as usize);
            found.push(s.offsets[hit.start] as usize..end);
        }
    }
    found.sort_unstable_by_key(|r| (r.start, r.end));
    found.dedup_by(|next, kept| {
        let joins = next.start <= kept.end;
        if joins {
            kept.end = kept.end.max(next.end);
        }
        joins
    });
    found
}

/// Combine visit count and age in seconds into a bounded frecency priority
/// (`0..=400`) suitable as a `base_score` for [`rank`].
pub fn frecency_score(visits: u32, age_seconds: i64) -> i32 {
    if visits == 0 {
        return 0;
    }
    let age = age_seconds.max(0);
    let recency = if age < 3_600 {
        4.0
    } else if age < 86_400 {
        2.5
    } else if age < 7 * 86_400 {
        1.5
    } else if age < 30 * 86_400 {
        1.0
    } else {
        0.5
    };
    let raw = ((visits as f64).ln_1p() * recency * 25.0).round() as i32;
    raw.clamp(0, 400)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_word_boundaries_and_consecutive_matches() {
        let candidates = ["Continent", "New Tab", "Open in New Tab", "Notes"];
        let results = rank("nt", &candidates, &[0, 0, 0, 0], 10);
        assert_eq!(candidates[results[0].index], "New Tab");
        assert_eq!(results[0].positions, vec![0, 4]); // 'N' and 'T'
    }

    #[test]
    fn ignores_case_and_accents_with_accurate_byte_offsets() {
        let nfc = "Música vieja";
        let (_, pos) = score_one("mus", nfc).unwrap();
        // 'M' (0), 'ú' (1..3), 's' (3)
        assert_eq!(pos, vec![0, 1, 3]);
        assert!(nfc[pos[0] as usize..].starts_with('M'));
        assert!(nfc[pos[1] as usize..].starts_with('ú'));
        assert!(nfc[pos[2] as usize..].starts_with('s'));

        let nfd = "A\u{301}rbol";
        let (_, pos_nfd) = score_one("ar", nfd).unwrap();
        // 'A' at byte 0, '\u{301}' is 2 bytes (1..3), 'r' at byte 3
        assert_eq!(pos_nfd, vec![0, 3]);
        assert!(nfd[pos_nfd[1] as usize..].starts_with('r'));
    }

    #[test]
    fn supports_multi_word_out_of_order_and_empty_query_base_scores() {
        let candidates = ["Downloads", "Open in New Tab", "Desktop"];
        let base = [50, 10, 120];
        let empty = rank("", &candidates, &base, 10);
        assert_eq!(empty.iter().map(|r| candidates[r.index]).collect::<Vec<_>>(),
            ["Desktop", "Downloads", "Open in New Tab"]);

        let multi = rank("tab open", &candidates, &base, 10);
        assert_eq!(multi.len(), 1);
        assert_eq!(candidates[multi[0].index], "Open in New Tab");
        assert!(!multi[0].positions.is_empty());
    }

    #[test]
    fn occurrences_are_whole_letters_and_never_overlap() {
        let all = |text: &str, words: &[&str]| {
            let words: Vec<_> = words.iter().map(|w| name::fold(w)).collect();
            occurrences(text, &words).into_iter().map(|r| text[r].to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(all("Main domain.rs", &["main"]), ["Main", "main"]);
        assert_eq!(all("Cafe\u{301} x", &["cafe"]), ["Cafe\u{301}"]);
        assert_eq!(all("Straße", &["ss"]), ["ß"]);
        assert_eq!(all("banana", &["bana", "ana"]), ["banana"]);
        assert_eq!(all("a b", &["b", "a", "", "zz"]), ["a", "b"]);
    }

    #[test]
    fn exact_and_short_matches_rank_first() {
        let candidates = ["Copy to Other Pane", "Copy Path", "Copy"];
        let results = rank("copy", &candidates, &[0, 0, 0], 10);
        assert_eq!(candidates[results[0].index], "Copy");
        assert_eq!(candidates[results[1].index], "Copy Path");
    }

    #[test]
    fn frecency_rewards_recent_and_frequent() {
        let recent_many = frecency_score(20, 120);
        let recent_one = frecency_score(1, 120);
        let old_many = frecency_score(20, 60 * 86_400);
        assert!(recent_many > recent_one);
        assert!(recent_many > old_many);
        assert_eq!(frecency_score(0, 10), 0);
    }

    #[test]
    fn rank_matches_score_one_across_mixed_corpus() {
        let candidates = [
            "Informe Año 00000.pdf",
            "archivo_00001.txt",
            "Open in New Tab",
            "Música vieja.mp3",
            "A\u{301}rbol grande",
            "Copy Path",
            "Æther notes",
            "straße.txt",
            "Show Hidden Files",
            "Move to Trash",
        ];
        let base = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100];
        for query in ["inf", "ano pdf", "nt", "mus", "ar", "ae", "ss", "tab open", "trash"] {
            let ranked = rank(query, &candidates, &base, 0);
            let mut expected: Vec<FuzzyMatch> = candidates
                .iter()
                .enumerate()
                .filter_map(|(index, &cand)| {
                    score_one(query, cand).map(|(score, positions)| FuzzyMatch {
                        index,
                        score: score + base[index] / 4,
                        positions,
                    })
                })
                .collect();
            expected.sort_unstable_by(|a, b| b.score.cmp(&a.score).then_with(|| a.index.cmp(&b.index)));
            assert_eq!(ranked, expected, "mismatch for query {query:?}");
        }
    }
}
