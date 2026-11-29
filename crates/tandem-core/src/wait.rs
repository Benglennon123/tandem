//! What `wait_for` waits for, and whether a snapshot meets it.
//!
//! The engine polls the page's snapshot and asks [`WaitFor::is_met`] after each poll.

use std::time::Duration;

use crate::action::{Action, WAIT_MAX_MS};
use crate::snapshot::{NodeRef, SnapshotNode};

/// `wait_for`'s timeout when the agent gives none, in milliseconds.
pub const DEFAULT_WAIT_MS: u32 = 5_000;

/// How often the engine polls the page while it waits.
pub const WAIT_POLL: Duration = Duration::from_millis(100);

/// A checked `wait_for` condition.
///
/// - `text`: wait until the text shows.
/// - `gone`: wait until the text no longer shows.
/// - `ref` alone: wait until that node is gone, such as a spinner.
/// - `ref` with `text` or `gone`: look only inside that node.
///
/// Text matches ignore case and runs of whitespace, and may span several nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitFor {
    text: Option<String>,
    gone: Option<String>,
    target: Option<NodeRef>,
    timeout_ms: u32,
}

/// Why `wait_for`'s arguments were refused. Each message says what to pass instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitArgError {
    /// No `text`, `gone` or `ref` was given.
    Missing,
    /// `timeout_ms` is above [`WAIT_MAX_MS`] or zero.
    Timeout(u32),
}

impl std::fmt::Display for WaitArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str("pass text, gone or ref"),
            Self::Timeout(ms) => write!(
                f,
                "timeout_ms {ms} is out of range. Pass 1 to {WAIT_MAX_MS}, and call wait_for again to wait longer"
            ),
        }
    }
}

impl std::error::Error for WaitArgError {}

impl WaitFor {
    /// Checks `wait_for`'s arguments. Empty strings count as not given.
    ///
    /// # Errors
    ///
    /// [`WaitArgError`] when nothing is given to wait for, or the timeout is out of range.
    pub fn new(
        text: Option<String>,
        gone: Option<String>,
        target: Option<NodeRef>,
        timeout_ms: Option<u32>,
    ) -> Result<Self, WaitArgError> {
        let keep = |t: Option<String>| t.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
        let (text, gone) = (keep(text), keep(gone));
        let target = keep(target.map(|r| r.0)).map(NodeRef);
        if text.is_none() && gone.is_none() && target.is_none() {
            return Err(WaitArgError::Missing);
        }
        let timeout_ms = timeout_ms.unwrap_or(DEFAULT_WAIT_MS);
        if timeout_ms == 0 || timeout_ms > WAIT_MAX_MS {
            return Err(WaitArgError::Timeout(timeout_ms));
        }
        Ok(Self {
            text,
            gone,
            target,
            timeout_ms,
        })
    }

    /// The condition an [`Action::Wait`] holds, or `None` for any other action.
    ///
    /// # Errors
    ///
    /// [`WaitArgError`], as [`WaitFor::new`] gives.
    pub fn of(action: &Action) -> Option<Result<Self, WaitArgError>> {
        match action {
            Action::Wait {
                text,
                gone,
                target,
                timeout_ms,
            } => Some(Self::new(
                text.clone(),
                gone.clone(),
                target.clone(),
                Some(*timeout_ms),
            )),
            _ => None,
        }
    }

    /// The action that waits for this.
    #[must_use]
    pub fn into_action(self) -> Action {
        Action::Wait {
            text: self.text,
            gone: self.gone,
            target: self.target,
            timeout_ms: self.timeout_ms,
        }
    }

    /// How long to wait before giving up.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        Duration::from_millis(u64::from(self.timeout_ms))
    }

    /// True once the snapshot `nodes` meet every part of the condition.
    #[must_use]
    pub fn is_met(&self, nodes: &[SnapshotNode]) -> bool {
        let scope: &[SnapshotNode] = match &self.target {
            Some(r) => match find(nodes, r) {
                Some(node) => std::slice::from_ref(node),
                // The node is gone: that is what a ref alone waits for, and nothing
                // shows inside a node that is not there.
                None => return self.text.is_none(),
            },
            None => nodes,
        };
        if self.text.is_none() && self.gone.is_none() {
            return false;
        }
        let shown = normalize(&text_of(scope));
        let has = |t: &String| shown.contains(&normalize(t));
        self.text.as_ref().is_none_or(has) && !self.gone.as_ref().is_some_and(has)
    }

    /// What never happened, to follow "timed out waiting for" in the engine's error.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(t) = &self.text {
            parts.push(format!("\"{t}\" to show"));
        }
        if let Some(g) = &self.gone {
            parts.push(format!("\"{g}\" to go"));
        }
        let what = match (&self.target, parts.is_empty()) {
            (Some(r), true) => format!("{r} to go"),
            (Some(r), false) => format!("{} inside {r}", parts.join(" and ")),
            (None, _) => parts.join(" and "),
        };
        format!(
            "{what} for {} ms. Take a snapshot to see the page",
            self.timeout_ms
        )
    }
}

fn find<'a>(nodes: &'a [SnapshotNode], target: &NodeRef) -> Option<&'a SnapshotNode> {
    nodes.iter().find_map(|node| {
        if node.node_ref.as_ref() == Some(target) {
            Some(node)
        } else {
            find(&node.children, target)
        }
    })
}

/// Every name and value under `nodes`, in document order.
fn text_of(nodes: &[SnapshotNode]) -> String {
    fn walk(nodes: &[SnapshotNode], out: &mut String) {
        for node in nodes {
            for t in [Some(&node.name), node.value.as_ref()]
                .into_iter()
                .flatten()
            {
                out.push(' ');
                out.push_str(t);
            }
            walk(&node.children, out);
        }
    }
    let mut out = String::new();
    walk(nodes, &mut out);
    out
}

/// Lowercase, with every run of whitespace turned into one space.
fn normalize(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(r: &str, name: &str, children: Vec<SnapshotNode>) -> SnapshotNode {
        SnapshotNode {
            node_ref: (!r.is_empty()).then(|| NodeRef::from(r)),
            role: "generic".into(),
            name: name.into(),
            children,
            ..SnapshotNode::default()
        }
    }

    fn page() -> Vec<SnapshotNode> {
        let mut field = n("e6", "Search", vec![]);
        field.value = Some("blue mugs".into());
        vec![
            n("e1", "Orders", vec![]),
            n("e2", "Loading…", vec![]),
            n(
                "e3",
                "",
                vec![n("", "Showing", vec![]), n("e5", "3  results", vec![])],
            ),
            field,
        ]
    }

    fn wait(text: Option<&str>, gone: Option<&str>, r: Option<&str>) -> WaitFor {
        WaitFor::new(
            text.map(Into::into),
            gone.map(Into::into),
            r.map(NodeRef::from),
            None,
        )
        .unwrap()
    }

    #[test]
    fn text_matches_ignoring_case_and_spacing() {
        assert!(wait(Some("orders"), None, None).is_met(&page()));
        assert!(wait(Some("showing 3 RESULTS"), None, None).is_met(&page()));
        assert!(wait(Some("blue mugs"), None, None).is_met(&page()));
        assert!(!wait(Some("Saved"), None, None).is_met(&page()));
    }

    #[test]
    fn gone_waits_for_text_to_leave() {
        assert!(!wait(None, Some("loading"), None).is_met(&page()));
        assert!(wait(None, Some("error"), None).is_met(&page()));
    }

    #[test]
    fn text_and_gone_must_both_hold() {
        assert!(!wait(Some("orders"), Some("loading"), None).is_met(&page()));
        assert!(wait(Some("orders"), Some("error"), None).is_met(&page()));
    }

    #[test]
    fn a_ref_alone_waits_for_the_node_to_go() {
        assert!(!wait(None, None, Some("e2")).is_met(&page()));
        assert!(wait(None, None, Some("e9")).is_met(&page()));
    }

    #[test]
    fn a_ref_scopes_the_text() {
        assert!(wait(Some("3 results"), None, Some("e3")).is_met(&page()));
        assert!(!wait(Some("orders"), None, Some("e3")).is_met(&page()));
        assert!(wait(None, Some("loading"), Some("e3")).is_met(&page()));
        // Nothing shows inside a node that is gone.
        assert!(!wait(Some("orders"), None, Some("e9")).is_met(&page()));
        assert!(wait(None, Some("orders"), Some("e9")).is_met(&page()));
    }

    #[test]
    fn something_to_wait_for_is_required() {
        let err = WaitFor::new(Some("  ".into()), None, Some(NodeRef::from("")), None);
        assert_eq!(err, Err(WaitArgError::Missing));
    }

    #[test]
    fn the_timeout_is_capped() {
        let ok = WaitFor::new(Some("a".into()), None, None, Some(WAIT_MAX_MS)).unwrap();
        assert_eq!(ok.timeout(), Duration::from_millis(10_000));
        let default = WaitFor::new(Some("a".into()), None, None, None).unwrap();
        assert_eq!(default.timeout(), Duration::from_millis(5_000));
        for ms in [0, WAIT_MAX_MS + 1] {
            let err = WaitFor::new(Some("a".into()), None, None, Some(ms)).unwrap_err();
            assert_eq!(err, WaitArgError::Timeout(ms));
            assert!(err.to_string().contains("1 to 10000"));
        }
    }

    #[test]
    fn it_round_trips_through_the_action() {
        let w = wait(Some("Done"), None, Some("e3"));
        let action = w.clone().into_action();
        assert!(matches!(
            action,
            Action::Wait {
                timeout_ms: 5_000,
                ..
            }
        ));
        assert_eq!(WaitFor::of(&action), Some(Ok(w)));
        assert_eq!(WaitFor::of(&Action::Back), None);
    }

    #[test]
    fn a_timeout_says_what_never_happened() {
        let w = WaitFor::new(
            Some("Saved".into()),
            Some("Saving".into()),
            None,
            Some(2000),
        );
        assert_eq!(
            w.unwrap().describe(),
            "\"Saved\" to show and \"Saving\" to go for 2000 ms. Take a snapshot to see the page"
        );
        assert!(
            wait(None, None, Some("e2"))
                .describe()
                .starts_with("e2 to go for 5000 ms")
        );
        assert!(
            wait(Some("x"), None, Some("e3"))
                .describe()
                .starts_with("\"x\" to show inside e3")
        );
    }
}
