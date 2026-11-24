//! The accessibility tree. This is what agents see instead of pixels.

use serde::{Deserialize, Serialize};

/// A full accessibility tree for one page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AxTree {
    /// The root node, normally role `document`.
    pub root: AxNode,
}

/// One node in the accessibility tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct AxNode {
    /// Engine-local node reference. Agents pass it back to target actions.
    pub node_ref: u64,
    /// ARIA role, for example `link`, `button` or `heading`.
    pub role: String,
    /// Accessible name, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Child nodes in document order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<AxNode>,
}

impl AxNode {
    /// Creates a node with no name and no children.
    #[must_use]
    pub fn new(node_ref: u64, role: impl Into<String>) -> Self {
        Self {
            node_ref,
            role: role.into(),
            name: None,
            children: Vec::new(),
        }
    }

    /// Total number of nodes in this subtree, including `self`.
    #[must_use]
    pub fn len(&self) -> usize {
        1 + self.children.iter().map(AxNode::len).sum::<usize>()
    }

    /// Always false. A node counts itself. Present to satisfy the `len` convention.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }
}
