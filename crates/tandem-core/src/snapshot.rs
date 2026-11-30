//! Snapshots: what agents read instead of pixels.
//!
//! Engines build them from the browser's own accessibility tree. The text form is
//! what tools return. The node form is the same content as data, for code mode.

use serde::{Deserialize, Serialize};

/// How many bytes of snapshot text a tool returns unless the agent asks for another cap.
pub const DEFAULT_MAX_BYTES: usize = 24 * 1024;

/// A reference to one node, such as `e123`, or `f2e45` inside a frame.
///
/// Opaque to agents. An engine ties each ref to one node for the node's lifetime.
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct NodeRef(pub String);

impl NodeRef {
    /// The ref as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for NodeRef {
    fn from(s: &str) -> Self {
        Self(s.to_owned())
    }
}

impl std::fmt::Display for NodeRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Which nodes a snapshot keeps.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotMode {
    /// What an agent can act on, plus the headings and text that name it.
    #[default]
    Interactive,
    /// Every node.
    Full,
}

/// What to snapshot, and how much of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SnapshotOptions {
    /// Which nodes to keep.
    #[serde(default)]
    pub mode: SnapshotMode,
    /// Only this node's subtree. The whole page by default.
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub root: Option<NodeRef>,
    /// Only nodes whose text matches this, with their ancestors.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    /// Most bytes of text. [`DEFAULT_MAX_BYTES`] by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<usize>,
    /// Only what a click at this viewport point, in CSS pixels, would act on: the
    /// nearest button, link or other control under it, without a ref. Set by the
    /// broker to judge a click at a point before it runs, never by an agent.
    #[serde(skip)]
    pub at: Option<(u32, u32)>,
}

impl SnapshotOptions {
    /// The byte cap to apply.
    #[must_use]
    pub fn max_bytes(&self) -> usize {
        self.max_bytes.unwrap_or(DEFAULT_MAX_BYTES)
    }
}

/// A snapshot of a page, or of what changed on it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Snapshot {
    /// Compact text, one line per node.
    pub text: String,
    /// The same nodes as data, with long lists in full where the text cuts them short.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nodes: Vec<SnapshotNode>,
    /// True when the byte cap cut the text short.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
}

/// One node in a snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SnapshotNode {
    /// Ref to pass to actions. Only nodes an agent can act on or read have one.
    #[serde(default, rename = "ref", skip_serializing_if = "Option::is_none")]
    pub node_ref: Option<NodeRef>,
    /// Role, such as `button`, `link` or `heading`.
    pub role: String,
    /// Accessible name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// States, such as `checked`, `expanded` or `level=2`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
    /// A field's value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// A link's target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// A dropdown `<select>`'s options you can pick, by label.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Child nodes in document order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<SnapshotNode>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_default_to_interactive_with_the_cap() {
        let options: SnapshotOptions = serde_json::from_str("{}").unwrap();
        assert_eq!(options.mode, SnapshotMode::Interactive);
        assert_eq!(options.max_bytes(), DEFAULT_MAX_BYTES);
        let options: SnapshotOptions =
            serde_json::from_str(r#"{"mode":"full","ref":"e3","max_bytes":100}"#).unwrap();
        assert_eq!(options.root, Some(NodeRef::from("e3")));
        assert_eq!(options.max_bytes(), 100);
    }
}
