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
    /// `template` element to its detached contents fragment.
    templates: Vec<(NodeId, NodeId)>,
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
            templates: Vec::new(),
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

    /// The contents fragment of a `template` element, if it has one.
    #[must_use]
    pub fn template_contents(&self, template: NodeId) -> Option<NodeId> {
        self.templates
            .iter()
            .find(|(t, _)| *t == template)
            .map(|&(_, f)| f)
    }

    /// The contents fragment of a `template` element, created empty if missing.
    pub fn template_contents_or_create(&mut self, template: NodeId) -> NodeId {
        if let Some(f) = self.template_contents(template) {
            return f;
        }
        let f = self.create(NodeData::Fragment);
        self.templates.push((template, f));
        f
    }

    /// Records `fragment` as the contents of `template`. Used by the parser.
    pub(crate) fn set_template_contents(&mut self, template: NodeId, fragment: NodeId) {
        self.templates.retain(|(t, _)| *t != template);
        self.templates.push((template, fragment));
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

    /// Whether `ancestor` is `id` or one of its ancestors.
    #[must_use]
    pub fn is_inclusive_ancestor(&self, ancestor: NodeId, id: NodeId) -> bool {
        let mut next = Some(id);
        while let Some(current) = next {
            if current == ancestor {
                return true;
            }
            next = self.get(current).and_then(|n| n.parent);
        }
        false
    }

    /// Sets an attribute on an element, replacing any old value. Does nothing for other
    /// nodes or a missing ID.
    pub fn set_attr(&mut self, id: NodeId, key: &str, value: &str) {
        let Some(NodeData::Element { attrs, .. }) = self.get_mut(id).map(|n| &mut n.data) else {
            return;
        };
        match attrs.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => value.clone_into(v),
            None => attrs.push((key.to_owned(), value.to_owned())),
        }
    }

    /// Removes an attribute from an element, if present.
    pub fn remove_attr(&mut self, id: NodeId, key: &str) {
        if let Some(NodeData::Element { attrs, .. }) = self.get_mut(id).map(|n| &mut n.data) {
            attrs.retain(|(k, _)| k != key);
        }
    }

    /// Replaces the data of a text or comment node. Does nothing for other nodes.
    pub fn set_data(&mut self, id: NodeId, value: &str) {
        if let Some(NodeData::Text(t) | NodeData::Comment(t)) =
            self.get_mut(id).map(|n| &mut n.data)
        {
            value.clone_into(t);
        }
    }

    /// Detaches every child of `id`. Does nothing for a missing ID.
    pub fn clear_children(&mut self, id: NodeId) {
        let Some(node) = self.get_mut(id) else { return };
        let children = std::mem::take(&mut node.children);
        for child in children {
            if let Some(c) = self.get_mut(child) {
                c.parent = None;
            }
        }
    }

    /// Copies the subtree at `id` in `other` into this document, detached, and returns the
    /// new root's ID. Returns `None` if `id` is not in `other`.
    pub fn import(&mut self, other: &Document, id: NodeId) -> Option<NodeId> {
        let node = other.get(id)?;
        let copy = self.create(node.data.clone());
        for &child in &node.children {
            if let Some(c) = self.import(other, child) {
                self.append_child(copy, c);
            }
        }
        Some(copy)
    }

    /// Copies the subtree at `id`, detached, and returns the copy's ID.
    pub fn clone_node(&mut self, id: NodeId, deep: bool) -> Option<NodeId> {
        let node = self.get(id)?.clone();
        let copy = self.create(node.data);
        if deep {
            for child in node.children {
                if let Some(c) = self.clone_node(child, true) {
                    self.append_child(copy, c);
                }
            }
        }
        Some(copy)
    }

    /// The raw text of a subtree, as the DOM `textContent` returns it.
    #[must_use]
    pub fn raw_text(&self, id: NodeId) -> String {
        let mut out = String::new();
        for node in self.descendants(id) {
            if let Some(NodeData::Text(t)) = self.get(node).map(|n| &n.data) {
                out.push_str(t);
            }
        }
        out
    }

    /// Serializes the children of `id` as HTML, like `innerHTML`.
    #[must_use]
    pub fn inner_html(&self, id: NodeId) -> String {
        let mut out = String::new();
        if let Some(node) = self.get(id) {
            for &child in &node.children {
                self.serialize(child, &mut out);
            }
        }
        out
    }

    /// Serializes `id` and its subtree as HTML, like `outerHTML`.
    #[must_use]
    pub fn outer_html(&self, id: NodeId) -> String {
        let mut out = String::new();
        self.serialize(id, &mut out);
        out
    }

    fn serialize(&self, id: NodeId, out: &mut String) {
        let Some(node) = self.get(id) else { return };
        match &node.data {
            NodeData::Document | NodeData::Fragment => {
                for &child in &node.children {
                    self.serialize(child, out);
                }
            }
            NodeData::Text(t) => {
                let raw = node
                    .parent
                    .and_then(|p| self.get(p))
                    .and_then(Node::tag)
                    .is_some_and(|t| RAW_TEXT.contains(&t));
                if raw {
                    out.push_str(t);
                } else {
                    escape(t, false, out);
                }
            }
            NodeData::Comment(t) => {
                out.push_str("<!--");
                out.push_str(t);
                out.push_str("-->");
            }
            NodeData::Element { name, attrs } => {
                out.push('<');
                out.push_str(name);
                for (k, v) in attrs {
                    out.push(' ');
                    out.push_str(k);
                    out.push_str("=\"");
                    escape(v, true, out);
                    out.push('"');
                }
                out.push('>');
                if VOID.contains(&name.as_str()) {
                    return;
                }
                if let Some(contents) = self.template_contents(id) {
                    self.serialize(contents, out);
                }
                for &child in &node.children {
                    self.serialize(child, out);
                }
                out.push_str("</");
                out.push_str(name);
                out.push('>');
            }
        }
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

/// Elements with no end tag.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// Elements whose text is serialized without escaping.
const RAW_TEXT: &[&str] = &[
    "style",
    "script",
    "xmp",
    "iframe",
    "noembed",
    "noframes",
    "plaintext",
];

/// Escapes text or an attribute value for HTML serialization.
fn escape(text: &str, attr: bool, out: &mut String) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '\u{a0}' => out.push_str("&nbsp;"),
            '"' if attr => out.push_str("&quot;"),
            '<' if !attr => out.push_str("&lt;"),
            '>' if !attr => out.push_str("&gt;"),
            c => out.push(c),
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
    fn attributes_clone_and_serialize() {
        let mut doc = Document::new();
        let div = doc.append_element(Document::ROOT, "div", &[("id", "a")]);
        doc.set_attr(div, "id", "b");
        doc.set_attr(div, "title", "x\"y");
        doc.append_text(div, "1 < 2 & 3");
        doc.append_element(div, "br", &[]);
        let script = doc.append_element(div, "script", &[]);
        doc.append_text(script, "a < b");
        assert_eq!(
            doc.outer_html(div),
            "<div id=\"b\" title=\"x&quot;y\">1 &lt; 2 &amp; 3<br><script>a < b</script></div>"
        );
        doc.remove_attr(div, "title");
        let copy = doc.clone_node(div, true).unwrap();
        assert_eq!(doc.get(copy).unwrap().parent, None);
        assert_eq!(doc.inner_html(copy), doc.inner_html(div));
        assert_eq!(doc.raw_text(div), "1 < 2 & 3a < b");
        assert!(doc.is_inclusive_ancestor(Document::ROOT, script));
        assert!(!doc.is_inclusive_ancestor(script, div));

        doc.clear_children(div);
        assert!(doc.get(div).unwrap().children.is_empty());
        assert_eq!(doc.get(script).unwrap().parent, None);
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
