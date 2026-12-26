//! Accent-insensitive fuzzy matching, highlight positions and frecency ranking
//! for the command palette.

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

/// Fold `text` into lowercase accent-stripped characters, remembering the UTF-8
/// byte offset in `text` of the base character that produced each folded char.
fn fold_with_offsets(text: &str) -> (Vec<char>, Vec<u32>, Vec<bool>) {
    let mut chars = Vec::with_capacity(text.len());
    let mut offsets = Vec::with_capacity(text.len());
    let mut is_upper = Vec::with_capacity(text.len());
    let mut tmp = String::with_capacity(4);

    for (byte_idx, c) in text.char_indices() {
        tmp.clear();
        name::fold_char(c, &mut tmp);
        let upper = c.is_uppercase();
        for fc in tmp.chars() {
            chars.push(fc);
            offsets.push(byte_idx as u32);
            is_upper.push(upper);
        }
    }
    (chars, offsets, is_upper)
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

/// Score and align a single query token against folded candidate characters.
/// Uses exact dynamic programming for normal lengths so word-boundary and
/// consecutive runs always win over scattered earlier matches.
fn match_token(
    query: &[char],
    cand: &[char],
    offsets: &[u32],
    is_upper: &[bool],
) -> Option<(i32, Vec<u32>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }
    if query.len() > cand.len() || !is_subsequence(query, cand) {
        return None;
    }

    let qn = query.len();
    let cn = cand.len();

    // Precompute per-position word-boundary bonus on candidate.
    let mut bonus = vec![0i32; cn];
    for i in 0..cn {
        if i == 0 {
            bonus[i] = 24;
        } else if cand[i - 1] == '/' {
            bonus[i] = 28;
        } else if is_separator(cand[i - 1]) {
            bonus[i] = 20;
        } else if is_upper[i] && !is_upper[i - 1] {
            bonus[i] = 14;
        }
    }

    // Fallback to greedy alignment only for extraordinarily long strings.
    if qn > 64 || cn > 256 {
        let mut qi = 0;
        let mut score = 0i32;
        let mut prev: Option<usize> = None;
        let mut matched = Vec::with_capacity(qn);
        for i in 0..cn {
            if cand[i] == query[qi] {
                score += 16 + bonus[i];
                if prev == Some(i.wrapping_sub(1)) {
                    score += 18;
                }
                prev = Some(i);
                matched.push(offsets[i]);
                qi += 1;
                if qi == qn {
                    break;
                }
            }
        }
        return Some((score - (cn as i32) / 4, matched));
    }

    const NEG_INF: i32 = i32::MIN / 4;
    // match_dp[qi * cn + ci]: best score matching query[0..=qi] ending at cand[ci].
    // best_prev[qi * cn + ci]: best score matching query[0..=qi] ending at <= cand[ci].
    let mut match_dp = vec![NEG_INF; qn * cn];
    let mut back = vec![0u16; qn * cn];
    let mut best_score = vec![NEG_INF; cn];
    let mut best_idx = vec![0u16; cn];

    for qi in 0..qn {
        let row = qi * cn;
        let qch = query[qi];
        let mut next_best_score = vec![NEG_INF; cn];
        let mut next_best_idx = vec![0u16; cn];

        for ci in qi..cn {
            if cand[ci] == qch {
                let char_score = 16 + bonus[ci];
                let (s, prev_ci) = if qi == 0 {
                    // Prefer earlier start slightly.
                    (char_score - (ci as i32) / 2, 0u16)
                } else {
                    // Option 1: consecutive match right after ci - 1.
                    let consec = match_dp[(qi - 1) * cn + (ci - 1)];
                    let consec_s = if consec > NEG_INF / 2 {
                        consec + char_score + 18
                    } else {
                        NEG_INF
                    };
                    // Option 2: best earlier match up to ci - 1 with a gap penalty.
                    let prev_s = best_score[ci - 1];
                    let prev_p = best_idx[ci - 1];
                    let gap_s = if prev_s > NEG_INF / 2 {
                        let gap = (ci - 1) as i32 - prev_p as i32;
                        prev_s + char_score - 3 - gap
                    } else {
                        NEG_INF
                    };
                    if consec_s >= gap_s {
                        (consec_s, (ci - 1) as u16)
                    } else {
                        (gap_s, prev_p)
                    }
                };
                match_dp[row + ci] = s;
                back[row + ci] = prev_ci;
            }

            let cur = match_dp[row + ci];
            if ci == qi || cur >= next_best_score[ci - 1] {
                next_best_score[ci] = cur;
                next_best_idx[ci] = ci as u16;
            } else {
                next_best_score[ci] = next_best_score[ci - 1];
                next_best_idx[ci] = next_best_idx[ci - 1];
            }
        }
        best_score = next_best_score;
        best_idx = next_best_idx;
    }

    let final_score = best_score[cn - 1];
    if final_score <= NEG_INF / 2 {
        return None;
    }

    // Reconstruct optimal match positions.
    let mut pos_idx = Vec::with_capacity(qn);
    let mut ci = best_idx[cn - 1] as usize;
    for qi in (0..qn).rev() {
        pos_idx.push(ci);
        if qi > 0 {
            ci = back[qi * cn + ci] as usize;
        }
    }
    pos_idx.reverse();

    let mut extra = -(cn as i32) / 4;
    if qn == cn && pos_idx[0] == 0 {
        extra += 100; // exact full match
    } else if pos_idx[0] == 0 && pos_idx.windows(2).all(|w| w[1] == w[0] + 1) {
        extra += 30; // contiguous prefix match
    }

    let mut byte_positions: Vec<u32> = pos_idx.into_iter().map(|i| offsets[i]).collect();
    byte_positions.sort_unstable();
    byte_positions.dedup();
    Some((final_score + extra, byte_positions))
}

/// Match `query` against a single `candidate`. Supports both single-word fuzzy
/// queries ("nt" -> "New Tab") and multi-word queries in any order ("tab new"
/// -> "Open in New Tab"), preferring contiguous in-order matches when both apply.
pub fn score_one(query: &str, candidate: &str) -> Option<(i32, Vec<u32>)> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Some((0, Vec::new()));
    }
    let (cand_chars, offsets, is_upper) = fold_with_offsets(candidate);
    if cand_chars.is_empty() {
        return None;
    }

    let words: Vec<Vec<char>> = trimmed
        .split_whitespace()
        .map(|w| name::fold(w).chars().collect::<Vec<_>>())
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        return Some((0, Vec::new()));
    }

    if words.len() == 1 {
        return match_token(&words[0], &cand_chars, &offsets, &is_upper);
    }

    // First try full folded query (preserving single spaces) for an exact/ordered bonus.
    let full_query: Vec<char> = name::fold(trimmed).chars().collect();
    let full_match = match_token(&full_query, &cand_chars, &offsets, &is_upper);

    // Also match each word independently so out-of-order words match too.
    let mut total_score = 0i32;
    let mut all_positions = Vec::new();
    for word in &words {
        let (s, pos) = match_token(word, &cand_chars, &offsets, &is_upper)?;
        total_score += s;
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
    let mut out = Vec::new();

    if trimmed.is_empty() {
        out.reserve(candidates.len());
        for (index, _) in candidates.iter().enumerate() {
            let base = base_scores.get(index).copied().unwrap_or(0);
            out.push(FuzzyMatch { index, score: base, positions: Vec::new() });
        }
    } else {
        for (index, &cand) in candidates.iter().enumerate() {
            if let Some((match_score, positions)) = score_one(trimmed, cand) {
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

    out.sort_unstable_by(|a, b| b.score.cmp(&a.score).then_with(|| a.index.cmp(&b.index)));
    if max_results > 0 && out.len() > max_results {
        out.truncate(max_results);
    }
    out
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
}
