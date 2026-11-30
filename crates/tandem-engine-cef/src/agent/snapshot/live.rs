//! The main frame's tree, kept between reads and patched where the page changed.
//!
//! A full read of a long page is tens of megabytes. After an action only a few
//! places change, so the CEF side reads those subtrees again and puts them here.
//! Children it has not read yet show as [`Live::holes`], and nodes no longer under
//! the root go in [`Live::prune`].

use std::collections::HashSet;

use serde_json::Value;

use super::node::{AxNode, Frame, holds_frame};

/// Roles whose name can come from what they hold, so a change inside renames them.
const NAMED_BY_CONTENT: &[&str] = &[
    "button",
    "link",
    "heading",
    "cell",
    "gridcell",
    "columnheader",
    "rowheader",
    "row",
    "option",
    "MenuListOption",
    "tab",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "treeitem",
    "checkbox",
    "radio",
    "switch",
    "tooltip",
    "DisclosureTriangle",
];

/// How a subtree went in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Put {
    /// It took the place of the subtree its root had. The root's ID.
    Replaced(String),
    /// Its root is new, under a known parent, whose child list must be read again.
    Added {
        /// The new root.
        root: String,
        /// Its parent.
        parent: String,
    },
    /// Its root is not in the tree, nor is its parent. Read from higher up.
    Unplaced,
}

/// One frame's tree, kept and patched.
#[derive(Debug, Clone, Default)]
pub(crate) struct Live {
    /// The frame, as a full read and the patches since left it.
    pub(crate) frame: Frame,
}

fn parse(nodes: Vec<Value>) -> Vec<AxNode> {
    nodes.into_iter().filter_map(AxNode::parse).collect()
}

impl Live {
    /// Keeps a frame a full read returned.
    pub(crate) fn new(frame: Frame) -> Self {
        Self { frame }
    }

    /// The tree has this node.
    pub(crate) fn has(&self, id: &str) -> bool {
        self.frame.nodes.contains_key(id)
    }

    /// Puts in a subtree, its root first, as `Accessibility.queryAXTree` returns it.
    pub(crate) fn put_subtree(&mut self, nodes: Vec<Value>) -> Put {
        let nodes = parse(nodes);
        let Some(root) = nodes.first() else {
            return Put::Unplaced;
        };
        let root_id = root.node_id.clone();
        let put = if self.has(&root_id) {
            self.remove_below(&root_id);
            Put::Replaced(root_id)
        } else {
            match &root.parent_id {
                Some(parent) if self.has(parent) => Put::Added {
                    root: root_id,
                    parent: parent.clone(),
                },
                _ => return Put::Unplaced,
            }
        };
        self.insert(nodes);
        put
    }

    /// Puts in nodes read one by one. Their subtrees stay as they were, and children
    /// they now have show as holes.
    pub(crate) fn put_nodes(&mut self, nodes: Vec<Value>) {
        let nodes = parse(nodes);
        self.insert(nodes);
    }

    /// Sets a node's children, as `Accessibility.getChildAXNodes` returns them.
    pub(crate) fn set_children(&mut self, parent: &str, children: Vec<Value>) {
        let ids: Vec<String> = children
            .iter()
            .filter_map(|c| c.get("nodeId")?.as_str().map(str::to_owned))
            .collect();
        let children = parse(children);
        if let Some(node) = self.frame.nodes.get_mut(parent) {
            node.child_ids = ids;
        }
        self.insert(children);
    }

    fn insert(&mut self, nodes: Vec<AxNode>) {
        for node in nodes {
            self.frame.nodes.insert(node.node_id.clone(), node);
        }
    }

    /// Removes everything below a node, leaving the node.
    fn remove_below(&mut self, id: &str) {
        let mut stack: Vec<String> = self
            .frame
            .nodes
            .get(id)
            .map(|n| n.child_ids.clone())
            .unwrap_or_default();
        while let Some(child) = stack.pop() {
            if let Some(node) = self.frame.nodes.remove(&child) {
                stack.extend(node.child_ids);
            }
        }
    }

    /// Nodes under the root whose children are not all in the tree yet.
    pub(crate) fn holes(&self) -> Vec<String> {
        let mut out = Vec::new();
        self.walk(|node| {
            let missing = !node.has_only_text_runs()
                && !holds_frame(node.role())
                && node.child_ids.iter().any(|c| !self.has(c));
            if missing {
                out.push(node.node_id.clone());
            }
        });
        out
    }

    /// Drops nodes that are no longer under the root.
    pub(crate) fn prune(&mut self) {
        let mut reached = HashSet::new();
        self.walk(|node| {
            reached.insert(node.node_id.clone());
        });
        self.frame.nodes.retain(|id, _| reached.contains(id));
    }

    /// The `backendDOMNodeId`s of a node's ancestors whose name may come from what
    /// they hold, nearest first.
    pub(crate) fn named_above(&self, id: &str) -> Vec<i64> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        let mut at = self.frame.nodes.get(id).and_then(|n| n.parent_id.clone());
        while let Some(parent) = at {
            if !seen.insert(parent.clone()) {
                break;
            }
            let Some(node) = self.frame.nodes.get(&parent) else {
                break;
            };
            if let Some(backend) = node.backend
                && NAMED_BY_CONTENT.contains(&node.role())
            {
                out.push(backend);
            }
            at = node.parent_id.clone();
        }
        out
    }

    fn walk(&self, mut visit: impl FnMut(&AxNode)) {
        let mut seen = HashSet::new();
        let mut stack: Vec<&String> = self.frame.root.iter().collect();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            if let Some(node) = self.frame.nodes.get(id) {
                visit(node);
                stack.extend(node.child_ids.iter());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tandem_core::SnapshotMode;

    use super::super::refs::Refs;
    use super::super::{RawFrame, read_frames};
    use super::*;

    fn node(id: &str, parent: Option<&str>, role: &str, name: &str, kids: &[&str]) -> Value {
        json!({
            "nodeId": id,
            "parentId": parent,
            "backendDOMNodeId": id.parse::<i64>().unwrap_or(0),
            "role": { "value": role },
            "name": { "value": name },
            "childIds": kids,
        })
    }

    fn page() -> Vec<Value> {
        vec![
            node("1", None, "RootWebArea", "T", &["2", "5"]),
            node("2", Some("1"), "list", "", &["3"]),
            node("3", Some("2"), "listitem", "", &["4"]),
            node("4", Some("3"), "StaticText", "One", &["-9"]),
            json!({ "nodeId": "-9", "parentId": "4", "role": { "value": "InlineTextBox" } }),
            node("5", Some("1"), "button", "Add", &["6"]),
            node("6", Some("5"), "StaticText", "Add", &[]),
        ]
    }

    fn live(nodes: Vec<Value>) -> Live {
        Live::new(Frame::parse(RawFrame {
            id: "main".to_owned(),
            nodes,
            ..RawFrame::default()
        }))
    }

    fn lines(live: &Live) -> Vec<String> {
        let mut refs = Refs::default();
        read_frames("http://x.test/", &[&live.frame], &mut refs).lines(SnapshotMode::Full)
    }

    #[test]
    fn text_runs_are_never_kept() {
        let live = live(page());
        assert!(!live.has("-9"));
        assert!(live.holes().is_empty(), "a text's runs are not holes");
    }

    #[test]
    fn a_subtree_read_again_replaces_the_old_one() {
        let mut live = live(page());
        let put = live.put_subtree(vec![
            node("2", Some("1"), "list", "", &["7"]),
            node("7", Some("2"), "listitem", "", &["8"]),
            node("8", Some("7"), "StaticText", "Two", &[]),
        ]);
        assert_eq!(put, Put::Replaced("2".to_owned()));
        assert!(!live.has("3") && !live.has("4"), "the old items go");
        assert!(lines(&live).iter().any(|l| l.contains("Two")));
        assert!(!lines(&live).iter().any(|l| l.contains("One")));
    }

    #[test]
    fn a_new_subtree_waits_for_its_parent_and_unknown_children_are_holes() {
        let mut live = live(page());
        let put = live.put_subtree(vec![
            node("10", Some("1"), "heading", "New", &["11"]),
            node("11", Some("10"), "StaticText", "New", &[]),
        ]);
        assert_eq!(
            put,
            Put::Added {
                root: "10".to_owned(),
                parent: "1".to_owned()
            }
        );
        assert!(
            !lines(&live).iter().any(|l| l.contains("New")),
            "not shown until the parent lists it"
        );
        live.put_nodes(vec![node(
            "1",
            None,
            "RootWebArea",
            "T",
            &["2", "10", "5", "12"],
        )]);
        assert_eq!(live.holes(), vec!["1".to_owned()]);
        live.set_children(
            "1",
            vec![
                node("2", Some("1"), "list", "", &["3"]),
                node("10", Some("1"), "heading", "New", &["11"]),
                node("12", Some("1"), "StaticText", "Tail", &[]),
            ],
        );
        assert!(live.holes().is_empty());
        let text = lines(&live).join("\n");
        assert!(text.contains("heading \"New\""), "{text}");
        assert!(text.contains("Tail"), "{text}");
        assert!(!text.contains("Add"), "the button left the root's children");
        live.prune();
        assert!(!live.has("5") && !live.has("6"));
    }

    #[test]
    fn an_orphan_subtree_is_not_placed() {
        let mut live = live(page());
        let put = live.put_subtree(vec![node("20", Some("99"), "button", "X", &[])]);
        assert_eq!(put, Put::Unplaced);
        assert!(!live.has("20"));
        assert_eq!(live.put_subtree(Vec::new()), Put::Unplaced);
    }

    #[test]
    fn names_from_content_are_found_above_a_change() {
        let live = live(page());
        assert_eq!(live.named_above("6"), vec![5]);
        assert!(
            live.named_above("4").is_empty(),
            "a listitem is not named by its text"
        );
    }
}
