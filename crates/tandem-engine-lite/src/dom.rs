//! A lean, arena-backed DOM.
//!
//! Nodes live in one `Vec` and refer to each other by [`NodeId`]. This is cheap to build,
//! cheap to drop, and easy to expose to V8 later as integer handles.

/// Index of a node in its [`Document`]. Also used as the accessibility `node_ref`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub usize);

/// What a node holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodeData {
    /// The document root.
    Document,
    /// An element with a lowercase local name and its attributes.
    Element {
        /// Lowercase tag name, for example `a` or `button`.
        name: String,
        /// Attributes in source order.
        attrs: Vec<(String, String)>,
    },
    /// A text node.
    Text(String),
}

/// One DOM node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    /// Parent, or `None` for the root.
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

    /// Number of nodes, including the root.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Always false, the root is always present.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Appends a new node as the last child of `parent` and returns its ID.
    ///
    /// # Panics
    /// Panics if `parent` is not a node in this document.
    pub fn append(&mut self, parent: NodeId, data: NodeData) -> NodeId {
        let id = NodeId(self.nodes.len());
        self.nodes.push(Node {
            parent: Some(parent),
            children: Vec::new(),
            data,
        });
        self.nodes[parent.0].children.push(id);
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
