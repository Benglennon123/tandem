//! A lean, arena-backed DOM.
//!
//! Nodes live in one `Vec` and refer to each other by [`NodeId`]. This is cheap to build,
//! cheap to drop, and easy to expose to V8 later as integer handles.
//!
//! A node can be detached: it is in the arena but has no parent. The parser creates nodes
//! detached and then attaches them. Removed nodes stay in the arena, unreachable from the
//! root, until the document is dropped.

/// Index of a node in its [`Document`]. Also used as the accessibility `node_ref`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

/// What a node holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeData {
    /// The document root.
    Document,
    /// A document fragment, for example the contents of a `template`. Never attached.
    Fragment,
    /// An element with its local name and attributes.
    Element {
        /// Local name, for example `a` or `button`. HTML names are lowercase. SVG and
        /// MathML names keep their case, for example `foreignObject`.
        name: String,
        /// Attributes in source order.
        attrs: Vec<(String, String)>,
    },
    /// A text node.
    Text(String),
    /// A comment.
    Comment(String),
}

/// One DOM node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// Parent, or `None` for the root and detached nodes.
    pub parent: Option<NodeId>,
    /// Children in document order.
    pub children: Vec<NodeId>,
    /// Node payload.
    pub data: NodeData,
}

impl Node {
    /// The value of an attribute, if this is an element that has it.
    #[must_use]
    pub fn attr(&self, key: &str) -> Option<&str> {
        match &self.data {
            NodeData::Element { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }

    /// The tag name, if this is an element.
    #[must_use]
    pub fn tag(&self) -> Option<&str> {
        match &self.data {
            NodeData::Element { name, .. } => Some(name),
            _ => None,
        }
    }
}

/// A `script` element found in a document, ready for the JS step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// The `script` element.
    pub node: NodeId,
    /// The `src` attribute, if the script is external.
    pub src: Option<String>,
    /// The `type` attribute, if set.
    pub kind: Option<String>,
    /// Inline source text, exactly as written. Empty for most external scripts.
    pub source: String,
}

/// A document: an arena of nodes with the root at index 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    nodes: Vec<Node>,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// The root node's ID.
    pub const ROOT: NodeId = NodeId(0);

    /// Creates a document containing only the root.
    #[must_use]
    pub fn new() -> Self {
        Self {
            nodes: vec![Node {
                parent: None,
                children: Vec::new(),
                data: NodeData::Document,
            }],
        }
    }

    /// Looks up a node. Returns `None` for an ID from another document.
    #[must_use]
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0)
    }

    /// Mutable lookup, for the parser.
    pub(crate) fn get_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id.0)
    }

    /// Number of nodes in the arena, including the root and detached nodes.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Always false, the root is always present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Creates a detached node and returns its ID.
    pub fn create(&mut self, data: NodeData) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            parent: None,
            children: Vec::new(),
            data,
        });
        id
    }

    /// Appends a new node as the last child of `parent` and returns its ID.
    ///
    /// # Panics
    /// Panics if `parent` is not a node in this document.
    pub fn append(&mut self, parent: NodeId, data: NodeData) -> NodeId {
        let id = self.create(data);
        self.append_child(parent, id);
        id
    }

    /// Convenience for appending an element with attributes.
    pub fn append_element(&mut self, parent: NodeId, name: &str, attrs: &[(&str, &str)]) -> NodeId {
        let attrs = attrs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        self.append(
            parent,
            NodeData::Element {
                name: name.to_ascii_lowercase(),
                attrs,
            },
        )
    }

    /// Convenience for appending a text node.
    pub fn append_text(&mut self, parent: NodeId, text: &str) -> NodeId {
        self.append(parent, NodeData::Text(text.to_owned()))
    }

    /// Moves `child` to the end of `parent`'s children, detaching it first.
    ///
    /// # Panics
    /// Panics if either ID is not a node in this document.
    pub fn append_child(&mut self, parent: NodeId, child: NodeId) {
        self.detach(child);
        self.nodes[child.0].parent = Some(parent);
        self.nodes[parent.0].children.push(child);
    }

    /// Moves `child` to just before `sibling`, detaching it first.
    /// Does nothing if `sibling` is detached.
    ///
    /// # Panics
    /// Panics if either ID is not a node in this document.
    pub fn insert_before(&mut self, sibling: NodeId, child: NodeId) {
        let Some(parent) = self.nodes[sibling.0].parent else {
            return;
        };
        self.detach(child);
        let siblings = &mut self.nodes[parent.0].children;
        let at = siblings
            .iter()
            .position(|&c| c == sibling)
            .unwrap_or(siblings.len());
        siblings.insert(at, child);
        self.nodes[child.0].parent = Some(parent);
    }

    /// Removes a node from its parent. It stays in the arena, detached.
    ///
    /// # Panics
    /// Panics if `id` is not a node in this document.
    pub fn detach(&mut self, id: NodeId) {
        if let Some(parent) = self.nodes[id.0].parent.take() {
            self.nodes[parent.0].children.retain(|&c| c != id);
        }
    }

    /// Moves all children of `from` to the end of `to`, keeping their order.
    ///
    /// # Panics
    /// Panics if either ID is not a node in this document.
    pub fn move_children(&mut self, from: NodeId, to: NodeId) {
        let moved = std::mem::take(&mut self.nodes[from.0].children);
        for &child in &moved {
            self.nodes[child.0].parent = Some(to);
        }
        self.nodes[to.0].children.extend(moved);
    }

    /// `id` and every node under it, in document order.
    #[must_use]
    pub fn descendants(&self, id: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![id];
        while let Some(next) = stack.pop() {
            let Some(node) = self.get(next) else { continue };
            out.push(next);
            stack.extend(node.children.iter().rev());
        }
        out
    }

    /// Every `script` element reachable from the root, in document order.
    #[must_use]
    pub fn scripts(&self) -> Vec<Script> {
        self.descendants(Self::ROOT)
            .into_iter()
            .filter_map(|id| {
                let node = self.get(id)?;
                (node.tag()? == "script").then(|| Script {
                    node: id,
                    src: node.attr("src").map(str::to_owned),
                    kind: node.attr("type").map(str::to_owned),
                    source: self.child_text(id),
                })
            })
            .collect()
    }

    /// Text of a node's direct text children, joined with no changes to whitespace.
    #[must_use]
    pub fn child_text(&self, id: NodeId) -> String {
        let Some(node) = self.get(id) else {
            return String::new();
        };
        node.children
            .iter()
            .filter_map(|&c| match &self.get(c)?.data {
                NodeData::Text(t) => Some(t.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Concatenated, whitespace-collapsed text of a subtree.
    #[must_use]
    pub fn text_content(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.collect_text(id, &mut out);
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    fn collect_text(&self, id: NodeId, out: &mut String) {
        let Some(node) = self.get(id) else { return };
        if let NodeData::Text(t) = &node.data {
            out.push_str(t);
            out.push(' ');
        }
        for &child in &node.children {
            self.collect_text(child, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(doc: &Document, parent: NodeId) -> Vec<String> {
        doc.get(parent)
            .unwrap()
            .children
            .iter()
            .map(|&c| doc.get(c).unwrap().tag().unwrap_or("#text").to_owned())
            .collect()
    }

    #[test]
    fn insert_detach_and_move_keep_links_consistent() {
        let mut doc = Document::new();
        let a = doc.append_element(Document::ROOT, "a", &[]);
        let c = doc.append_element(Document::ROOT, "c", &[]);
        let b = doc.create(NodeData::Element {
            name: "b".into(),
            attrs: vec![],
        });
        doc.insert_before(c, b);
        assert_eq!(tags(&doc, Document::ROOT), ["a", "b", "c"]);
        assert_eq!(doc.get(b).unwrap().parent, Some(Document::ROOT));

        doc.append_child(a, c);
        assert_eq!(tags(&doc, Document::ROOT), ["a", "b"]);
        assert_eq!(doc.get(c).unwrap().parent, Some(a));

        doc.move_children(Document::ROOT, c);
        assert!(doc.get(Document::ROOT).unwrap().children.is_empty());
        assert_eq!(tags(&doc, c), ["a", "b"]);

        doc.detach(b);
        assert_eq!(doc.get(b).unwrap().parent, None);
        assert_eq!(tags(&doc, c), ["a"]);
    }

    #[test]
    fn descendants_are_in_document_order() {
        let mut doc = Document::new();
        let a = doc.append_element(Document::ROOT, "a", &[]);
        let b = doc.append_element(a, "b", &[]);
        let c = doc.append_element(Document::ROOT, "c", &[]);
        assert_eq!(doc.descendants(Document::ROOT), [Document::ROOT, a, b, c]);
    }
}
