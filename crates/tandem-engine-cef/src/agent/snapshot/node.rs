//! One of Chromium's accessibility nodes, parsed, and the frame that holds them.
//!
//! A [`Frame`] is parsed once from a [`RawFrame`]. It keeps only what a snapshot
//! reads: no name sources, and no `InlineTextBox` nodes, which are most of a long
//! page's tree and never show.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::Value;

use super::RawFrame;

/// Why a node is ignored, for the reasons that hide its whole subtree.
const HIDDEN_REASONS: &[&str] = &[
    "ariaHiddenElement",
    "ariaHiddenSubtree",
    "inertElement",
    "inertSubtree",
    "notRendered",
    "notVisible",
];

/// The role of the text runs under each `StaticText`. Never shown.
pub(crate) const INLINE_TEXT: &str = "InlineTextBox";

/// True for the roles of an `iframe` element, whose frame's tree is read on its own
/// and goes under it. An `iframe` with `role="presentation"` or `"none"` is an
/// `IframePresentational`, but it still shows a frame.
pub(crate) fn holds_frame(role: &str) -> bool {
    matches!(role, "Iframe" | "IframePresentational")
}

/// One accessibility node, as a snapshot reads it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AxNode {
    pub(crate) node_id: String,
    #[serde(default)]
    pub(crate) ignored: bool,
    #[serde(default)]
    ignored_reasons: Vec<Prop>,
    role: Option<AxValue>,
    pub(crate) name: Option<AxValue>,
    pub(crate) value: Option<AxValue>,
    #[serde(default)]
    properties: Vec<Prop>,
    #[serde(default)]
    pub(crate) child_ids: Vec<String>,
    #[serde(rename = "backendDOMNodeId")]
    pub(crate) backend: Option<i64>,
    pub(crate) parent_id: Option<String>,
}

/// A value in a node: its role, name, value or a property.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct AxValue {
    value: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
struct Prop {
    name: String,
    value: Option<AxValue>,
}

impl AxValue {
    /// The value as text, whitespace collapsed.
    pub(crate) fn text(&self) -> String {
        match &self.value {
            Some(Value::String(s)) => normalize(s),
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::Bool(b)) => b.to_string(),
            _ => String::new(),
        }
    }
}

impl AxNode {
    /// Parses one node as DevTools sent it. `None` for a node no snapshot shows the
    /// inside of: a text run, or something that is not a node.
    pub(crate) fn parse(value: Value) -> Option<Self> {
        let node = serde_json::from_value::<Self>(value).ok()?;
        (node.role() != INLINE_TEXT).then_some(node)
    }

    pub(crate) fn role(&self) -> &str {
        match self.role.as_ref().and_then(|r| r.value.as_ref()) {
            Some(Value::String(s)) => s,
            _ => "",
        }
    }

    pub(crate) fn prop(&self, name: &str) -> Option<&Value> {
        self.properties
            .iter()
            .find(|p| p.name == name)
            .and_then(|p| p.value.as_ref()?.value.as_ref())
    }

    pub(crate) fn flag(&self, name: &str) -> bool {
        matches!(self.prop(name), Some(Value::Bool(true)))
            || matches!(self.prop(name), Some(Value::String(s)) if s == "true")
    }

    /// Ignored for a reason that hides its whole subtree.
    pub(crate) fn hidden(&self) -> bool {
        self.ignored_reasons.iter().any(|r| {
            HIDDEN_REASONS.contains(&r.name.as_str())
                && r.value
                    .as_ref()
                    .is_none_or(|v| v.value != Some(Value::Bool(false)))
        })
    }

    /// Its children are only text runs, which are never kept.
    pub(crate) fn has_only_text_runs(&self) -> bool {
        self.role() == "StaticText"
    }
}

/// Collapses runs of whitespace and trims.
pub(crate) fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One frame's nodes, parsed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Frame {
    /// The frame's DevTools ID.
    pub(crate) id: String,
    /// The child session the frame was read through, if it runs in another process.
    pub(crate) session: Option<String>,
    /// `backendDOMNodeId` of the `iframe` element that holds it.
    pub(crate) owner: Option<i64>,
    /// The session `owner` belongs to.
    pub(crate) owner_session: Option<String>,
    /// The nodes by ID.
    pub(crate) nodes: HashMap<String, AxNode>,
    /// The root node's ID.
    pub(crate) root: Option<String>,
    /// `backendDOMNodeId`s of its `draggable` elements.
    pub(crate) draggable: HashSet<i64>,
    /// `backendDOMNodeId`s of the elements whose text a person cannot see.
    pub(crate) hidden: HashSet<i64>,
}

impl Frame {
    /// Parses a frame's raw nodes.
    pub(crate) fn parse(raw: RawFrame) -> Self {
        let mut frame = Self {
            id: raw.id,
            session: raw.session,
            owner: raw.owner,
            owner_session: raw.owner_session,
            draggable: raw.draggable.into_iter().collect(),
            hidden: raw.hidden.into_iter().collect(),
            ..Self::default()
        };
        for value in raw.nodes {
            let Some(node) = AxNode::parse(value) else {
                continue;
            };
            if node.parent_id.is_none() && frame.root.is_none() {
                frame.root = Some(node.node_id.clone());
            }
            frame.nodes.insert(node.node_id.clone(), node);
        }
        frame
    }
}
