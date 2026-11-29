//! What changed between two snapshots of a tab, for an action's result.
//!
//! Lines both share at the start and the end are left out. What is left in between
//! shows as it was (`removed:`) and as it is (`added:`), lines kept as they are, under
//! a header that says where. When nothing is shared, as after loading a new page, only
//! the new lines show.

/// Most bytes of a diff. The agent takes a snapshot to read more.
pub(crate) const DIFF_MAX_BYTES: usize = 8 * 1024;

/// The largest middle, in old lines times new lines, matched line by line. A bigger
/// one shows as one block.
const MATCH_MAX: usize = 1 << 20;

/// One changed spot: lines `old` became lines `new`.
#[derive(Debug, PartialEq, Eq)]
struct Hunk {
    old: std::ops::Range<usize>,
    new: std::ops::Range<usize>,
}

/// The change from `old` to `new`, or `None` when nothing changed. Each changed spot
/// shows on its own, so a change at the top and one at the bottom leave the lines
/// between them out.
pub(crate) fn diff(old: &[String], new: &[String]) -> Option<String> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (&old[start..old.len() - tail], &new[start..new.len() - tail]);
    if a.is_empty() && b.is_empty() {
        return None;
    }
    let hunks: Vec<Hunk> = hunks(a, b)
        .into_iter()
        .map(|h| Hunk {
            old: h.old.start + start..h.old.end + start,
            new: h.new.start + start..h.new.end + start,
        })
        .collect();
    let fresh =
        hunks.len() == 1 && hunks[0].old == (0..old.len()) && hunks[0].new == (0..new.len());
    let mut lines = Vec::new();
    if fresh {
        lines.push(format!("new page, {} lines:", new.len()));
        lines.extend(new.iter().cloned());
    }
    for hunk in hunks.iter().filter(|_| !fresh) {
        lines.push(format!(
            "changed at line {} of {}:",
            (hunk.new.start + 1).min(new.len().max(1)),
            new.len()
        ));
        for (name, part) in [
            ("removed:", &old[hunk.old.clone()]),
            ("added:", &new[hunk.new.clone()]),
        ] {
            if !part.is_empty() {
                lines.push(name.to_owned());
                lines.extend(part.iter().cloned());
            }
        }
    }
    let mut text = String::new();
    for line in lines {
        if text.len() + line.len() + 1 > DIFF_MAX_BYTES {
            text.push_str("… more changed. Take a snapshot to read the page.\n");
            break;
        }
        text.push_str(&line);
        text.push('\n');
    }
    Some(text)
}

/// The changed spots between `a` and `b`, from their longest common subsequence of
/// lines. One block for all of it when they are too long to match.
fn hunks(a: &[String], b: &[String]) -> Vec<Hunk> {
    let whole = || {
        vec![Hunk {
            old: 0..a.len(),
            new: 0..b.len(),
        }]
    };
    if a.is_empty() || b.is_empty() || a.len().saturating_mul(b.len()) > MATCH_MAX {
        return whole();
    }
    // lcs[i][j]: the longest common run of a[i..] and b[j..].
    let w = b.len() + 1;
    let mut lcs = vec![0u32; (a.len() + 1) * w];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i * w + j] = if a[i] == b[j] {
                lcs[(i + 1) * w + j + 1] + 1
            } else {
                lcs[(i + 1) * w + j].max(lcs[i * w + j + 1])
            };
        }
    }
    let mut out: Vec<Hunk> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut open: Option<(usize, usize)> = None;
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            if let Some((oi, oj)) = open.take() {
                out.push(Hunk {
                    old: oi..i,
                    new: oj..j,
                });
            }
            i += 1;
            j += 1;
            continue;
        }
        open.get_or_insert((i, j));
        if j < b.len() && (i == a.len() || lcs[i * w + j + 1] >= lcs[(i + 1) * w + j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    if let Some((oi, oj)) = open {
        out.push(Hunk {
            old: oi..a.len(),
            new: oj..b.len(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &[&str]) -> Vec<String> {
        s.iter().map(|l| (*l).to_owned()).collect()
    }

    #[test]
    fn only_the_changed_middle_shows() {
        let old = lines(&[
            "- heading \"Cart\"",
            "- button \"Add\" [ref=e5]",
            "- text: 0 items",
        ]);
        let new = lines(&[
            "- heading \"Cart\"",
            "- button \"Add\" [ref=e5]",
            "- text: 1 item",
            "- button \"Checkout\" [ref=e9]",
        ]);
        assert_eq!(
            diff(&old, &new).unwrap(),
            "changed at line 3 of 4:\nremoved:\n- text: 0 items\nadded:\n- text: 1 item\n- button \"Checkout\" [ref=e9]\n"
        );
        assert_eq!(diff(&old, &old), None);
    }

    #[test]
    fn a_big_change_is_cut_short() {
        let new: Vec<String> = (0..2000).map(|i| format!("- text: line {i}")).collect();
        let text = diff(&["- heading \"Old\"".to_owned()], &new).unwrap();
        assert!(
            text.starts_with("new page, 2000 lines:\n- text: line 0\n"),
            "{text}"
        );
        assert!(text.len() <= DIFF_MAX_BYTES + 80);
        assert!(text.ends_with("Take a snapshot to read the page.\n"));
    }

    #[test]
    fn changes_at_the_top_and_the_bottom_show_apart() {
        let mut old = vec!["- grid \"Sheet\" [ref=e1]:".to_owned()];
        old.extend((0..40).map(|i| format!("  - row \"{i}\"")));
        old.push("  - … 261 more items".to_owned());
        let mut new = old.clone();
        new[0] = "- grid \"Sheet\" [focused] [ref=e1]:".to_owned();
        new[41] = "  - … 260 more rows".to_owned();
        assert_eq!(
            diff(&old, &new).unwrap(),
            "changed at line 1 of 42:\nremoved:\n- grid \"Sheet\" [ref=e1]:\nadded:\n- grid \"Sheet\" [focused] [ref=e1]:\n\
             changed at line 42 of 42:\nremoved:\n  - … 261 more items\nadded:\n  - … 260 more rows\n"
        );
    }
}
