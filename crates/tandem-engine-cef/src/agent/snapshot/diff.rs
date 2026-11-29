//! What changed between two snapshots of a tab, for an action's result.
//!
//! Lines both share at the start and the end are left out. What is left in between
//! shows as it was (`removed:`) and as it is (`added:`), lines kept as they are, under
//! a header that says where. When nothing is shared, as after loading a new page, only
//! the new lines show.

/// Most bytes of a diff. The agent takes a snapshot to read more.
pub(crate) const DIFF_MAX_BYTES: usize = 8 * 1024;

/// The change from `old` to `new`, or `None` when nothing changed.
pub(crate) fn diff(old: &[String], new: &[String]) -> Option<String> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old[start..]
        .iter()
        .rev()
        .zip(new[start..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let removed = &old[start..old.len() - tail];
    let added = &new[start..new.len() - tail];
    if removed.is_empty() && added.is_empty() {
        return None;
    }
    let fresh = start == 0 && tail == 0;
    let mut text = if fresh {
        format!("new page, {} lines:\n", new.len())
    } else {
        format!("changed at line {} of {}:\n", start + 1, new.len())
    };
    let removed = if fresh { &[][..] } else { removed };
    let header =
        |name: &str, part: &[String]| (!part.is_empty() && !fresh).then(|| name.to_owned());
    let lines = header("removed:", removed)
        .into_iter()
        .chain(removed.iter().cloned())
        .chain(header("added:", added))
        .chain(added.iter().cloned());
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
}
