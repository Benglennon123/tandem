//! What changed between two snapshots of a tab, for an action's result.
//!
//! Lines both share at the start and the end are left out. What is left in between
//! shows as it was (`removed:`) and as it is (`added:`), lines kept as they are, under
//! a header that says where. When nothing is shared, as after loading a new page, only
//! the new lines show.
//!
//! Lines are matched without their refs or focus. A list drawn again with new nodes reads the
//! same, so it shows as one note, not as every row removed and added. An action moves
//! a gone ref to the one node with its role and name.

/// Most bytes of a diff. The agent takes a snapshot to read more.
pub(crate) const DIFF_MAX_BYTES: usize = 8 * 1024;

/// Most removed lines shown whole. A longer run shows its first and last.
const REMOVED_MAX: usize = 6;

/// The largest middle, in old lines times new lines, matched line by line. A bigger
/// one shows as one block.
const MATCH_MAX: usize = 1 << 20;

/// An action's result when its page did not change.
pub(crate) const NOTHING: &str = "nothing changed\n";

/// The same, when the same action did nothing just before too.
const NOTHING_AGAIN: &str =
    "nothing changed again. This does nothing here, so doing it again will not help\n";

/// The same action doing nothing this many times in a row fails, so a script that
/// loops on a dead button stops.
pub(crate) const DEAD_END_AFTER: u32 = 3;

/// True when `old` and `new` read the same, refs aside, as when a page draws the
/// same list again.
pub(crate) fn reads_same(old: &[String], new: &[String]) -> bool {
    old.len() == new.len() && keys(old) == keys(new)
}

/// An action's result `text` when it did nothing `before` times in a row already:
/// said plainly from the second time.
pub(crate) fn note_repeat(text: &mut String, before: u32) {
    if before > 0 {
        NOTHING_AGAIN.clone_into(text);
    }
}

/// The error for an action that did nothing [`DEAD_END_AFTER`] times in a row. The
/// op's name comes before it.
pub(crate) const DEAD_END: &str =
    "changed nothing 3 times in a row. It does nothing here, so try something else";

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
    let (old_keys, new_keys) = (keys(old), keys(new));
    let (old_k, new_k) = (&old_keys[..], &new_keys[..]);
    let start = old_k.iter().zip(new_k).take_while(|(a, b)| a == b).count();
    let tail = old_k[start..]
        .iter()
        .rev()
        .zip(new_k[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (
        &old_k[start..old.len() - tail],
        &new_k[start..new.len() - tail],
    );
    if a.is_empty() && b.is_empty() {
        let moved = moved_refs(old, new, 0..old.len(), 0..new.len());
        return (moved > 0).then(|| reref_note(moved));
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
        let removed = &old[hunk.old.clone()];
        if removed.len() > REMOVED_MAX {
            // The agent saw these. Their ends say what went.
            lines.push(format!("removed {} lines:", removed.len()));
            lines.push(removed[0].clone());
            lines.push(format!("… {} more", removed.len() - 2));
            lines.extend(removed.last().cloned());
        } else if !removed.is_empty() {
            lines.push("removed:".to_owned());
            lines.extend(removed.iter().cloned());
        }
        let added = &new[hunk.new.clone()];
        if !added.is_empty() {
            lines.push("added:".to_owned());
            lines.extend(added.iter().cloned());
        }
    }
    let mut moved = moved_refs(old, new, 0..start, 0..start);
    moved += moved_refs(
        old,
        new,
        old.len() - tail..old.len(),
        new.len() - tail..new.len(),
    );
    moved += matched_moves(
        old,
        new,
        &hunks,
        start..old.len() - tail,
        start..new.len() - tail,
    );
    if moved > 0 && !fresh {
        lines.push(reref_note(moved).trim_end().to_owned());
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

/// A line without its ref or focus, for matching. Focus moving onto the node an
/// action touched says nothing new.
fn keys(lines: &[String]) -> Vec<String> {
    lines.iter().map(|l| unfocused(&without_ref(l))).collect()
}

fn unfocused(line: &str) -> String {
    line.replacen(" [focused]", "", 1)
}

fn without_ref(line: &str) -> String {
    let Some(at) = line.find(" [ref=") else {
        return line.to_owned();
    };
    match line[at + 6..].find(']') {
        Some(end) => format!("{}{}", &line[..at], &line[at + 6 + end + 1..]),
        None => line.to_owned(),
    }
}

/// How many lines, paired one to one, read the same but have a new ref.
fn moved_refs(
    old: &[String],
    new: &[String],
    a: std::ops::Range<usize>,
    b: std::ops::Range<usize>,
) -> usize {
    old[a]
        .iter()
        .zip(&new[b])
        .filter(|(x, y)| unfocused(x) != unfocused(y))
        .count()
}

/// The same count for the lines between the changed spots of the middle.
fn matched_moves(
    old: &[String],
    new: &[String],
    hunks: &[Hunk],
    a: std::ops::Range<usize>,
    b: std::ops::Range<usize>,
) -> usize {
    let (mut i, mut j, mut moved) = (a.start, b.start, 0);
    for hunk in hunks.iter().chain(std::iter::once(&Hunk {
        old: a.end..a.end,
        new: b.end..b.end,
    })) {
        moved += moved_refs(old, new, i..hunk.old.start, j..hunk.new.start);
        (i, j) = (hunk.old.end, hunk.new.end);
    }
    moved
}

fn reref_note(moved: usize) -> String {
    format!(
        "{moved} lines read the same but have new refs. An old ref still works while its role and name are unique.\n"
    )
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

    #[test]
    fn the_same_action_doing_nothing_twice_says_so() {
        let mut text = NOTHING.to_owned();
        note_repeat(&mut text, 0);
        assert_eq!(text, NOTHING);
        note_repeat(&mut text, 1);
        assert!(text.starts_with("nothing changed again."), "{text}");
        let old = lines(&["- button \"Next\" [ref=e1]", "- row \"A\" [ref=e2]"]);
        let redrawn = lines(&["- button \"Next\" [ref=e1]", "- row \"A\" [ref=e9]"]);
        let moved = lines(&["- button \"Next\" [ref=e1]", "- row \"B\" [ref=e9]"]);
        assert!(reads_same(&old, &redrawn));
        assert!(!reads_same(&old, &moved));
        assert!(DEAD_END.starts_with(&format!("changed nothing {DEAD_END_AFTER} times")));
    }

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
    fn a_list_drawn_again_shows_only_what_changed() {
        let old = lines(&[
            "- grid \"Orders\" [ref=e1]:",
            "  - row \"A-1\" [ref=e2]:",
            "    - button \"Flag A-1\" [ref=e3]",
            "  - row \"A-2\" [ref=e4]:",
            "    - button \"Flag A-2\" [ref=e5]",
        ]);
        let new = lines(&[
            "- grid \"Orders\" [ref=e1]:",
            "  - row \"A-1\" [ref=e12]:",
            "    - button \"Flag A-1\" [ref=e13]:",
            "      - text: Flagged",
            "  - row \"A-2\" [ref=e14]:",
            "    - button \"Flag A-2\" [ref=e15]",
        ]);
        assert_eq!(
            diff(&old, &new).unwrap(),
            "changed at line 3 of 6:\nremoved:\n    - button \"Flag A-1\" [ref=e3]\nadded:\n    - button \"Flag A-1\" [ref=e13]:\n      - text: Flagged\n\
             3 lines read the same but have new refs. An old ref still works while its role and name are unique.\n"
        );
        let same: Vec<String> = old.iter().map(|l| l.replace("[ref=e", "[ref=e9")).collect();
        assert!(
            diff(&old, &same)
                .unwrap()
                .starts_with("5 lines read the same")
        );
    }

    #[test]
    fn a_long_removed_run_shows_its_ends() {
        let old: Vec<String> = (0..20).map(|i| format!("- row \"{i}\"")).collect();
        let new: Vec<String> = (40..42).map(|i| format!("- row \"{i}\"")).collect();
        let mut both = vec!["- heading \"Orders\"".to_owned()];
        let (mut a, mut b) = (both.clone(), both.split_off(0));
        a.extend(old);
        b.extend(new);
        assert_eq!(
            diff(&a, &b).unwrap(),
            "changed at line 2 of 3:\nremoved 20 lines:\n- row \"0\"\n… 18 more\n- row \"19\"\nadded:\n- row \"40\"\n- row \"41\"\n"
        );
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
        new[0] = "- grid \"Sheet\" [disabled] [ref=e1]:".to_owned();
        new[41] = "  - … 260 more rows".to_owned();
        assert_eq!(
            diff(&old, &new).unwrap(),
            "changed at line 1 of 42:\nremoved:\n- grid \"Sheet\" [ref=e1]:\nadded:\n- grid \"Sheet\" [disabled] [ref=e1]:\n\
             changed at line 42 of 42:\nremoved:\n  - … 261 more items\nadded:\n  - … 260 more rows\n"
        );
    }

    #[test]
    fn focus_alone_is_no_change() {
        let old = lines(&[
            "- link \"Download CSV\" [ref=e27]",
            "- button \"Save\" [ref=e28]",
        ]);
        let new = lines(&[
            "- link \"Download CSV\" [focused] [ref=e27]",
            "- button \"Save\" [ref=e28]",
        ]);
        assert_eq!(diff(&old, &new), None);
    }
}
