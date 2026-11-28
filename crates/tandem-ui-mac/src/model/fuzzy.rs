//! Fuzzy matching for the command bar.
//!
//! The pattern must appear in the candidate as a subsequence, ignoring case.
//! Among all ways to place it, the best scoring one wins. Matches score more when
//! they are consecutive, start a word, or start the candidate.

/// Points for each matched character.
const MATCH: i64 = 16;
/// Extra points when a match directly follows the previous one.
const CONSECUTIVE: i64 = 12;
/// Extra points when a match starts a word.
const BOUNDARY: i64 = 10;
/// Extra points when a match is the first character of the candidate.
const FIRST: i64 = 8;
/// Points lost per skipped character between matches.
const GAP: i64 = 1;
/// Cap on the penalty for skipped characters before the first match.
const LEADING_CAP: i64 = 8;

/// A successful match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    /// Higher is better. Only comparable for the same pattern.
    pub score: i64,
    /// Character indices in the candidate that matched, in order.
    pub indices: Vec<usize>,
}

impl Match {
    /// True when the matched characters sit next to each other, as in a substring match.
    #[must_use]
    pub fn is_contiguous(&self) -> bool {
        self.indices.windows(2).all(|w| w[1] == w[0] + 1)
    }
}

fn fold(c: char) -> char {
    if c.is_ascii() {
        c.to_ascii_lowercase()
    } else {
        c.to_lowercase().next().unwrap_or(c)
    }
}

fn bonus(chars: &[char], j: usize) -> i64 {
    if j == 0 {
        return BOUNDARY + FIRST;
    }
    let prev = chars[j - 1];
    let cur = chars[j];
    if (!prev.is_alphanumeric() && cur.is_alphanumeric())
        || (prev.is_lowercase() && cur.is_uppercase())
    {
        BOUNDARY
    } else {
        0
    }
}

/// True if `pat` appears in `text` in order. Most candidates fail this, and it
/// is far cheaper than the scoring table.
fn is_subsequence(pat: &[char], text: &[char]) -> bool {
    let mut want = pat.iter();
    let mut next = want.next();
    for c in text {
        if next == Some(c) {
            next = want.next();
        }
    }
    next.is_none()
}

/// No score yet: the pattern character cannot sit here.
const NONE: i64 = i64::MIN;

/// Matches `pattern` against `candidate`. Returns `None` if it is not a subsequence.
#[must_use]
pub fn fuzzy_match(pattern: &str, candidate: &str) -> Option<Match> {
    let pat: Vec<char> = pattern
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(fold)
        .collect();
    if pat.is_empty() {
        return Some(Match {
            score: 0,
            indices: Vec::new(),
        });
    }
    let chars: Vec<char> = candidate.chars().collect();
    let folded: Vec<char> = chars.iter().copied().map(fold).collect();
    let (m, n) = (pat.len(), chars.len());
    if m > n || !is_subsequence(&pat, &folded) {
        return None;
    }
    let bonuses: Vec<i64> = (0..n).map(|j| bonus(&chars, j)).collect();

    // score[i * n + j]: best score with pattern[i] matched at candidate[j].
    // from[i * n + j]: where pattern[i - 1] was matched on that best path.
    let mut score = vec![NONE; m * n];
    let mut from = vec![0usize; m * n];

    for j in 0..n {
        if folded[j] == pat[0] {
            let lead = i64::try_from(j).unwrap_or(LEADING_CAP).min(LEADING_CAP);
            score[j] = MATCH + bonuses[j] - lead;
        }
    }
    for i in 1..m {
        let (above, row) = score.split_at_mut(i * n);
        let above = &above[(i - 1) * n..];
        let row = &mut row[..n];
        let from = &mut from[i * n..(i + 1) * n];
        // Best of above[k] + k over k <= j - 2, with its k.
        let mut best_gap: Option<(i64, usize)> = None;
        for j in i..n {
            if j >= 2 && above[j - 2] != NONE {
                let v = above[j - 2] + i64::try_from(j - 2).unwrap_or(0);
                if best_gap.is_none_or(|(b, _)| v > b) {
                    best_gap = Some((v, j - 2));
                }
            }
            if folded[j] != pat[i] {
                continue;
            }
            let consecutive = (above[j - 1] != NONE).then(|| (above[j - 1] + CONSECUTIVE, j - 1));
            let gapped = best_gap.map(|(v, k)| {
                let skipped = i64::try_from(j - 1).unwrap_or(0);
                (v - skipped * GAP, k)
            });
            let best = match (consecutive, gapped) {
                (Some(c), Some(g)) => Some(if c.0 >= g.0 { c } else { g }),
                (c, g) => c.or(g),
            };
            if let Some((s, k)) = best {
                row[j] = s + MATCH + bonuses[j];
                from[j] = k;
            }
        }
    }

    let (mut j, best) = score[(m - 1) * n..]
        .iter()
        .enumerate()
        .filter(|&(_, &s)| s != NONE)
        .map(|(j, &s)| (j, s))
        .max_by_key(|&(j, s)| (s, std::cmp::Reverse(j)))?;
    let mut indices = vec![0; m];
    for i in (0..m).rev() {
        indices[i] = j;
        j = from[i * n + j];
    }
    Some(Match {
        score: best,
        indices,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subsequence_required() {
        assert!(fuzzy_match("gh", "GitHub").is_some());
        assert!(fuzzy_match("hg", "GitHub").is_none());
        assert!(fuzzy_match("xyz", "GitHub").is_none());
        assert!(fuzzy_match("githubs", "GitHub").is_none());
    }

    #[test]
    fn empty_pattern_matches_everything() {
        assert_eq!(fuzzy_match("", "anything").map(|m| m.score), Some(0));
        assert_eq!(fuzzy_match("  ", "anything").map(|m| m.score), Some(0));
    }

    #[test]
    fn case_is_ignored() {
        assert_eq!(
            fuzzy_match("GIT", "github").map(|m| m.indices),
            Some(vec![0, 1, 2])
        );
    }

    #[test]
    fn prefers_consecutive_and_word_starts() {
        let prefix = fuzzy_match("doc", "docs.rs").unwrap().score;
        let scattered = fuzzy_match("doc", "dark orange cat").unwrap().score;
        let buried = fuzzy_match("doc", "xxdxxoxxc").unwrap().score;
        assert!(prefix > scattered, "{prefix} vs {scattered}");
        assert!(scattered > buried, "{scattered} vs {buried}");
    }

    #[test]
    fn picks_the_best_placement_not_the_first() {
        // Greedy would take the "g" in "big"; the best path uses "GitHub".
        let m = fuzzy_match("gh", "big GitHub").unwrap();
        assert_eq!(m.indices, vec![4, 7]);
    }

    #[test]
    fn camel_case_counts_as_word_start() {
        let camel = fuzzy_match("ts", "TandemShell").unwrap().score;
        let flat = fuzzy_match("ts", "tandemshell").unwrap().score;
        assert!(camel > flat);
    }

    #[test]
    fn contiguous_tells_substring_matches_apart() {
        assert!(fuzzy_match("hub", "github.com").unwrap().is_contiguous());
        assert!(
            !fuzzy_match("hub", "hello umbrella bob")
                .unwrap()
                .is_contiguous()
        );
    }
}
