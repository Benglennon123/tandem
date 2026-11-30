//! What an action's result reports changes against: the agent's last snapshot of the
//! tab, in its mode.
//!
//! An action that moves the page to a new URL, as a route change in an app does,
//! often swaps the main content for text with no controls, such as a list of names.
//! Interactive mode leaves that text out, so the agent would need another snapshot to
//! read it. So the baseline also keeps the page in full mode, when the page is small
//! enough, and a result after a URL change diffs in full mode.

use tandem_core::SnapshotMode;

use super::{Item, Read, diff, text};

/// The most bytes of full mode lines kept beside an interactive baseline. A bigger
/// page reports a URL change in its own mode.
const FULL_MAX: usize = 32 * 1024;

/// Most nodes a page may have for its full mode lines to be kept, so a big page
/// never pays for lines it would drop.
const FULL_NODES: usize = 1_500;

fn count(items: &[Item]) -> usize {
    items.iter().map(|i| 1 + count(&i.children)).sum()
}

/// The lines a later action's result diffs against.
#[derive(Debug, Clone)]
pub(crate) struct Baseline {
    mode: SnapshotMode,
    lines: Vec<String>,
    /// The page in full mode, beside an interactive baseline of a small page.
    full: Option<Vec<String>>,
    url: Option<String>,
}

impl Baseline {
    /// The baseline for `read`, as a snapshot in `mode` sees it.
    pub(crate) fn of(read: &Read, mode: SnapshotMode) -> Self {
        let full = (mode == SnapshotMode::Interactive && count(&read.items) <= FULL_NODES)
            .then(|| read.lines(SnapshotMode::Full))
            .filter(|lines| text::bytes(lines) <= FULL_MAX);
        Self {
            mode,
            lines: read.lines(mode),
            full,
            url: read.url.clone(),
        }
    }

    /// What changed from this baseline to `read`, whether it reads the same, refs
    /// aside, and the baseline for the next action. After a URL change it diffs in
    /// full mode, when both sides have it.
    pub(crate) fn changes(&self, read: &Read) -> (String, bool, Baseline) {
        let next = Baseline::of(read, self.mode);
        let moved = self.url.is_some() && read.url != self.url;
        let (old, new) = match (&self.full, &next.full) {
            (Some(old), Some(new)) if moved => (old, new),
            _ => (&self.lines, &next.lines),
        };
        let text = diff::diff(old, new).unwrap_or_else(|| diff::NOTHING.to_owned());
        let same = diff::reads_same(&self.lines, &next.lines);
        (text, same, next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::snapshot::{Item, Read};

    fn node(role: &str, name: &str, children: Vec<Item>) -> Item {
        Item {
            role: role.into(),
            name: name.into(),
            node_ref: Some(format!("e{}", name.len()).as_str().into()),
            actionable: role == "link",
            children,
            ..Item::default()
        }
    }

    fn page(url: &str, body: Vec<Item>) -> Read {
        let mut items = vec![node("link", "Members", vec![])];
        items.extend(body);
        Read::of_items(url, items)
    }

    #[test]
    fn a_route_change_reports_the_new_text() {
        let before = page(
            "http://a.test/p/orion",
            vec![Item::text("Lead: Katherine".into())],
        );
        let names = node(
            "list",
            "",
            vec![node("listitem", "Dorothy Vaughan", vec![])],
        );
        let after = page("http://a.test/p/orion/members", vec![names.clone()]);
        let base = Baseline::of(&before, SnapshotMode::Interactive);
        let (text, _, next) = base.changes(&after);
        assert!(text.contains("Dorothy Vaughan"), "{text}");
        assert!(text.contains("Lead: Katherine"), "{text}");

        let same = page("http://a.test/p/orion/members", vec![names]);
        let (text, _, _) = next.changes(&same);
        assert_eq!(text, "nothing changed\n");
    }

    #[test]
    fn the_same_url_keeps_the_snapshot_mode() {
        let before = page("http://a.test/p", vec![Item::text("one".into())]);
        let after = page("http://a.test/p", vec![Item::text("two".into())]);
        let (text, _, _) = Baseline::of(&before, SnapshotMode::Interactive).changes(&after);
        assert_eq!(text, "nothing changed\n", "interactive mode shows no text");
    }

    #[test]
    fn a_big_page_keeps_no_full_lines() {
        let section = |s: usize| {
            let lines = (0..50).map(|i| Item::text(format!("line {i} of section {s}")));
            node("region", &format!("Section {s}"), lines.collect())
        };
        let big = page("http://a.test/doc", (0..50).map(section).collect());
        assert!(Baseline::of(&big, SnapshotMode::Interactive).full.is_none());
        assert!(Baseline::of(&big, SnapshotMode::Full).full.is_none());
    }
}
