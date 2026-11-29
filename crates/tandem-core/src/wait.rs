//! What `wait_for` waits for, and whether a snapshot meets it.
//!
//! The engine polls the accessibility tree and asks [`WaitFor::is_met`] after each
//! poll. The matcher works on any tree through [`WaitNode`], so it does not depend on
//! the snapshot's exact shape.

use std::time::Duration;

/// Longest `wait_for` an agent may ask for, in milliseconds.
pub const MAX_WAIT_MS: u64 = 10_000;

/// `wait_for`'s timeout when the agent gives none, in milliseconds.
pub const DEFAULT_WAIT_MS: u64 = 5_000;

/// How often the engine polls the tree while it waits.
pub const WAIT_POLL: Duration = Duration::from_millis(100);

/// A node the matcher can read. Implemented by the snapshot's node type.
pub trait WaitNode: Sized {
    /// True if this node's ref is `node_ref`.
    fn has_ref(&self, node_ref: &str) -> bool;
    /// The text this node shows on its own, such as its name and value.
    fn own_text(&self) -> impl Iterator<Item = &str>;
    /// Child nodes in document order.
    fn child_nodes(&self) -> &[Self];
}

/// A checked `wait_for` condition.
///
/// - `text`: wait until the text shows.
/// - `gone`: wait until the text no longer shows.
/// - `node_ref` alone: wait until that node is gone, such as a spinner.
/// - `node_ref` with `text` or `gone`: look only inside that node.
///
/// Text matches ignore case and runs of whitespace, and may span several nodes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitFor {
    text: Option<String>,
    gone: Option<String>,
    node_ref: Option<String>,
    timeout: Duration,
}

/// Why `wait_for`'s arguments were refused. Each message says what to pass instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaitArgError {
    /// No `text`, `gone` or `ref` was given.
    Missing,
    /// `timeout_ms` is above [`MAX_WAIT_MS`] or zero.
    Timeout(u64),
}

impl std::fmt::Display for WaitArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => f.write_str("pass text, gone or ref"),
            Self::Timeout(ms) => write!(
                f,
                "timeout_ms {ms} is out of range. Pass 1 to {MAX_WAIT_MS}, then call wait_for again"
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
        node_ref: Option<String>,
        timeout_ms: Option<u64>,
    ) -> Result<Self, WaitArgError> {
        let text = text.map(|t| normalize(&t)).filter(|t| !t.is_empty());
        let gone = gone.map(|t| normalize(&t)).filter(|t| !t.is_empty());
        let node_ref = node_ref
            .map(|r| r.trim().to_owned())
            .filter(|r| !r.is_empty());
        if text.is_none() && gone.is_none() && node_ref.is_none() {
            return Err(WaitArgError::Missing);
        }
        let ms = timeout_ms.unwrap_or(DEFAULT_WAIT_MS);
        if ms == 0 || ms > MAX_WAIT_MS {
            return Err(WaitArgError::Timeout(ms));
        }
        Ok(Self {
            text,
            gone,
            node_ref,
            timeout: Duration::from_millis(ms),
        })
    }

    /// How long to wait before giving up.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// The node ref this condition looks inside, or waits to go.
    #[must_use]
    pub fn node_ref(&self) -> Option<&str> {
        self.node_ref.as_deref()
    }

    /// True once the tree under `root` meets every part of the condition.
    #[must_use]
    pub fn is_met<N: WaitNode>(&self, root: &N) -> bool {
        let scope = match &self.node_ref {
            Some(r) => find(root, r),
            None => Some(root),
        };
        let Some(scope) = scope else {
            // The node is gone: that is what a ref alone waits for, and nothing
            // shows inside a node that is not there.
            return self.text.is_none();
        };
        if self.text.is_none() && self.gone.is_none() {
            return false;
        }
        let shown = normalize(&subtree_text(scope));
        let text_ok = self.text.as_ref().is_none_or(|t| shown.contains(t));
        let gone_ok = self.gone.as_ref().is_none_or(|g| !shown.contains(g));
        text_ok && gone_ok
    }

    /// One line for the agent when the wait times out, saying what never happened.
    #[must_use]
    pub fn timed_out(&self) -> String {
        let ms = self.timeout.as_millis();
        let mut parts = Vec::new();
        if let Some(t) = &self.text {
            parts.push(format!("\"{t}\" never showed"));
        }
        if let Some(g) = &self.gone {
            parts.push(format!("\"{g}\" never went away"));
        }
        let what = match (&self.node_ref, parts.is_empty()) {
            (Some(r), true) => format!("{r} never went away"),
            (Some(r), false) => format!("{} inside {r}", parts.join(" and ")),
            (None, _) => parts.join(" and "),
        };
        format!("timed out after {ms} ms: {what}. Take a snapshot to see the page")
    }
}

fn find<'a, N: WaitNode>(node: &'a N, node_ref: &str) -> Option<&'a N> {
    if node.has_ref(node_ref) {
        return Some(node);
    }
    node.child_nodes().iter().find_map(|c| find(c, node_ref))
}

fn subtree_text<N: WaitNode>(node: &N) -> String {
    fn walk<N: WaitNode>(node: &N, out: &mut String) {
        for t in node.own_text() {
            out.push(' ');
            out.push_str(t);
        }
        for c in node.child_nodes() {
            walk(c, out);
        }
    }
    let mut out = String::new();
    walk(node, &mut out);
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

    struct Node {
        r: &'static str,
        text: Vec<&'static str>,
        children: Vec<Node>,
    }

    impl WaitNode for Node {
        fn has_ref(&self, node_ref: &str) -> bool {
            self.r == node_ref
        }
        fn own_text(&self) -> impl Iterator<Item = &str> {
            self.text.iter().copied()
        }
        fn child_nodes(&self) -> &[Self] {
            &self.children
        }
    }

    fn n(r: &'static str, text: &[&'static str], children: Vec<Node>) -> Node {
        Node {
            r,
            text: text.to_vec(),
            children,
        }
    }

    fn page() -> Node {
        n(
            "e1",
            &["Orders"],
            vec![
                n("e2", &["Loading…"], vec![]),
                n(
                    "e3",
                    &[],
                    vec![
                        n("e4", &["Showing"], vec![]),
                        n("e5", &["3  results"], vec![]),
                    ],
                ),
            ],
        )
    }

    fn wait(text: Option<&str>, gone: Option<&str>, r: Option<&str>) -> WaitFor {
        WaitFor::new(
            text.map(Into::into),
            gone.map(Into::into),
            r.map(Into::into),
            None,
        )
        .unwrap()
    }

    #[test]
    fn text_matches_ignoring_case_and_spacing() {
        assert!(wait(Some("orders"), None, None).is_met(&page()));
        assert!(wait(Some("showing 3 RESULTS"), None, None).is_met(&page()));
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
        let err = WaitFor::new(Some("  ".into()), None, Some(String::new()), None);
        assert_eq!(err, Err(WaitArgError::Missing));
    }

    #[test]
    fn the_timeout_is_capped() {
        let ok = WaitFor::new(Some("a".into()), None, None, Some(MAX_WAIT_MS)).unwrap();
        assert_eq!(ok.timeout(), Duration::from_millis(MAX_WAIT_MS));
        let default = WaitFor::new(Some("a".into()), None, None, None).unwrap();
        assert_eq!(default.timeout(), Duration::from_millis(DEFAULT_WAIT_MS));
        for ms in [0, MAX_WAIT_MS + 1] {
            let err = WaitFor::new(Some("a".into()), None, None, Some(ms)).unwrap_err();
            assert_eq!(err, WaitArgError::Timeout(ms));
            assert!(err.to_string().contains("1 to 10000"));
        }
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
            w.unwrap().timed_out(),
            "timed out after 2000 ms: \"saved\" never showed and \"saving\" never went away. \
             Take a snapshot to see the page"
        );
        assert_eq!(
            wait(None, None, Some("e2")).timed_out(),
            "timed out after 5000 ms: e2 never went away. Take a snapshot to see the page"
        );
        assert!(
            wait(Some("x"), None, Some("e3"))
                .timed_out()
                .contains("\"x\" never showed inside e3")
        );
    }
}
