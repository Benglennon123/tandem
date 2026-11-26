//! HTML parsing into the lean DOM.
//!
//! html5ever's tree builder writes straight into the [`Document`] arena through
//! [`TreeSink`], with no intermediate tree. Parsing never fails. Like a browser, html5ever
//! recovers from malformed markup, and parse errors are only logged at trace level.
//!
//! Template contents go into a detached [`NodeData::Fragment`], so they never show up in
//! the live tree. Doctype and quirks mode are dropped, since there is no layout.

use std::borrow::Cow;
use std::cell::{Ref, RefCell};
use std::collections::HashMap;
use std::sync::LazyLock;

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, ParseOpts, QualName, local_name, ns};

use crate::dom::{Document, NodeData, NodeId};

/// Parses a full HTML document.
#[must_use]
pub fn parse_document(html: &str) -> Document {
    html5ever::parse_document(Sink::default(), ParseOpts::default()).one(html)
}

/// Parses an HTML fragment as if it were the `innerHTML` of a `context` element.
///
/// The parsed nodes are the children of [`Document::ROOT`] in the result. A `context`
/// name that is not a known HTML element is parsed as a `div`'s contents would be.
#[must_use]
pub fn parse_fragment(html: &str, context: &str) -> Document {
    let context = QualName::new(None, ns!(html), html5ever::LocalName::from(context));
    let mut doc =
        html5ever::parse_fragment(Sink::default(), ParseOpts::default(), context, vec![], true)
            .one(html);
    // html5ever puts the nodes under an `html` element on the root. Lift them up.
    if let Some(&html) = doc.get(Document::ROOT).and_then(|r| r.children.first()) {
        doc.detach(html);
        doc.move_children(html, Document::ROOT);
    }
    doc
}

/// Returned by `elem_name` for a handle that is not an element. html5ever only asks
/// about elements, so this is a fallback rather than a code path.
static NOT_AN_ELEMENT: LazyLock<QualName> =
    LazyLock::new(|| QualName::new(None, ns!(), local_name!("")));

/// Tree builder state. `RefCell` because html5ever's sink methods take `&self`.
#[derive(Default)]
struct Sink {
    doc: RefCell<Document>,
    /// Full qualified names. The DOM keeps only the local name, but the tree builder
    /// needs the namespace to tell HTML, SVG and MathML apart.
    names: RefCell<HashMap<NodeId, QualName>>,
    /// `template` element to its contents fragment.
    templates: RefCell<HashMap<NodeId, NodeId>>,
}

impl Sink {
    fn create(&self, data: NodeData) -> NodeId {
        self.doc.borrow_mut().create(data)
    }

    /// Appends text to `parent`, merging into its last child if that is already text.
    fn append_text(&self, parent: NodeId, text: &str) {
        let mut doc = self.doc.borrow_mut();
        let last = doc.get(parent).and_then(|n| n.children.last().copied());
        if let Some(NodeData::Text(existing)) =
            last.and_then(|id| doc.get_mut(id)).map(|n| &mut n.data)
        {
            existing.push_str(text);
            return;
        }
        doc.append(parent, NodeData::Text(text.to_owned()));
    }

    /// Inserts text before `sibling`, merging into the previous sibling if that is text.
    fn insert_text_before(&self, sibling: NodeId, text: &str) {
        let mut doc = self.doc.borrow_mut();
        let Some(parent) = doc.get(sibling).and_then(|n| n.parent) else {
            return;
        };
        let prev = doc.get(parent).and_then(|p| {
            let at = p.children.iter().position(|&c| c == sibling)?;
            at.checked_sub(1).and_then(|i| p.children.get(i).copied())
        });
        if let Some(NodeData::Text(existing)) =
            prev.and_then(|id| doc.get_mut(id)).map(|n| &mut n.data)
        {
            existing.push_str(text);
            return;
        }
        let id = doc.create(NodeData::Text(text.to_owned()));
        doc.insert_before(sibling, id);
    }
}

fn attr_name(name: &QualName) -> String {
    match &name.prefix {
        Some(prefix) => format!("{prefix}:{}", name.local),
        None => name.local.to_string(),
    }
}

impl TreeSink for Sink {
    type Handle = NodeId;
    type Output = Document;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> Document {
        let mut doc = self.doc.into_inner();
        for (template, contents) in self.templates.into_inner() {
            doc.set_template_contents(template, contents);
        }
        doc
    }

    fn parse_error(&self, msg: Cow<'static, str>) {
        tracing::trace!(%msg, "html parse error");
    }

    fn get_document(&self) -> NodeId {
        Document::ROOT
    }

    fn elem_name<'a>(&'a self, target: &'a NodeId) -> Ref<'a, QualName> {
        Ref::map(self.names.borrow(), |names| {
            names.get(target).unwrap_or(&NOT_AN_ELEMENT)
        })
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> NodeId {
        let id = self.create(NodeData::Element {
            name: name.local.to_string(),
            attrs: attrs
                .iter()
                .map(|a| (attr_name(&a.name), a.value.to_string()))
                .collect(),
        });
        if flags.template {
            let contents = self.create(NodeData::Fragment);
            self.templates.borrow_mut().insert(id, contents);
        }
        self.names.borrow_mut().insert(id, name);
        id
    }

    fn create_comment(&self, text: StrTendril) -> NodeId {
        self.create(NodeData::Comment(text.to_string()))
    }

    fn create_pi(&self, _target: StrTendril, data: StrTendril) -> NodeId {
        // Processing instructions only exist in XML. Keep the data as a comment.
        self.create(NodeData::Comment(data.to_string()))
    }

    fn append(&self, parent: &NodeId, child: NodeOrText<NodeId>) {
        match child {
            NodeOrText::AppendNode(node) => self.doc.borrow_mut().append_child(*parent, node),
            NodeOrText::AppendText(text) => self.append_text(*parent, &text),
        }
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        let has_parent = self
            .doc
            .borrow()
            .get(*element)
            .is_some_and(|n| n.parent.is_some());
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        _public: StrTendril,
        _system: StrTendril,
    ) {
        tracing::trace!(%name, "doctype ignored");
    }

    fn get_template_contents(&self, target: &NodeId) -> NodeId {
        self.templates
            .borrow()
            .get(target)
            .copied()
            .unwrap_or(*target)
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        tracing::trace!(?mode, "quirks mode ignored");
    }

    fn append_before_sibling(&self, sibling: &NodeId, new_node: NodeOrText<NodeId>) {
        match new_node {
            NodeOrText::AppendNode(node) => self.doc.borrow_mut().insert_before(*sibling, node),
            NodeOrText::AppendText(text) => self.insert_text_before(*sibling, &text),
        }
    }

    fn add_attrs_if_missing(&self, target: &NodeId, attrs: Vec<Attribute>) {
        let mut doc = self.doc.borrow_mut();
        let Some(NodeData::Element {
            attrs: existing, ..
        }) = doc.get_mut(*target).map(|n| &mut n.data)
        else {
            return;
        };
        for attr in attrs {
            let key = attr_name(&attr.name);
            if !existing.iter().any(|(k, _)| *k == key) {
                existing.push((key, attr.value.to_string()));
            }
        }
    }

    fn remove_from_parent(&self, target: &NodeId) {
        self.doc.borrow_mut().detach(*target);
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        self.doc.borrow_mut().move_children(*node, *new_parent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y;
    use tandem_core::AxNode;

    /// `role` or `role:name` for each node, indented by depth. Easy to assert on.
    fn outline(node: &AxNode, depth: usize, out: &mut Vec<String>) {
        let label = match &node.name {
            Some(name) => format!("{}{}:{name}", "  ".repeat(depth), node.role),
            None => format!("{}{}", "  ".repeat(depth), node.role),
        };
        out.push(label);
        for child in &node.children {
            outline(child, depth + 1, out);
        }
    }

    fn tree(html: &str) -> Vec<String> {
        let mut out = Vec::new();
        outline(&a11y::build(&parse_document(html)).root, 0, &mut out);
        out
    }

    #[test]
    fn fragment_parses_in_context() {
        let doc = parse_fragment("<b>x</b> y", "div");
        assert_eq!(doc.inner_html(Document::ROOT), "<b>x</b> y");
        // Table rows only parse in a table context.
        let doc = parse_fragment("<tr><td>1</td></tr>", "tbody");
        assert_eq!(doc.inner_html(Document::ROOT), "<tr><td>1</td></tr>");
    }

    #[test]
    fn builds_html_head_and_body_around_fragments() {
        let doc = parse_document("<p>hi");
        let html = doc.get(Document::ROOT).unwrap().children[0];
        let tags: Vec<_> = doc
            .get(html)
            .unwrap()
            .children
            .iter()
            .map(|&c| doc.get(c).unwrap().tag().unwrap())
            .collect();
        assert_eq!(doc.get(html).unwrap().tag(), Some("html"));
        assert_eq!(tags, ["head", "body"]);
    }

    #[test]
    fn headings_links_and_buttons() {
        let html = r#"<!doctype html>
            <title>Sign in</title>
            <h1>Welcome   back</h1>
            <nav><a href="/help">Help</a> <a>not a link</a></nav>
            <button type="submit">Sign <b>in</b></button>"#;
        assert_eq!(
            tree(html),
            [
                "document",
                "  heading:Welcome back",
                "  navigation",
                "    link:Help",
                "    text:not a link",
                "  button:Sign in",
            ]
        );
    }

    #[test]
    fn form_controls_get_roles_and_names() {
        let html = r#"<form>
            <input type="email" aria-label="Email">
            <input type="password" placeholder="Password">
            <input type="checkbox"> Remember me
            <select aria-label="Country"><option>UK</option></select>
            <textarea placeholder="Notes"></textarea>
            <input type="submit" aria-label="Go">
        </form>"#;
        assert_eq!(
            tree(html),
            [
                "document",
                "  form",
                "    textbox:Email",
                "    textbox:Password",
                "    checkbox",
                "    text:Remember me",
                "    combobox:Country",
                "      text:UK",
                "    textbox:Notes",
                "    button:Go",
            ]
        );
    }

    #[test]
    fn nested_lists() {
        let html = "<ul><li>One<ul><li>One A</li></ul></li><li>Two</ul>";
        assert_eq!(
            tree(html),
            [
                "document",
                "  list",
                "    listitem:One One A",
                "      text:One",
                "      list",
                "        listitem:One A",
                "          text:One A",
                "    listitem:Two",
                "      text:Two",
            ]
        );
    }

    #[test]
    fn recovers_from_malformed_markup() {
        // A mismatched heading end tag, unclosed tags, a stray end tag, misnested
        // formatting, and text inside a table, which is foster-parented before it.
        let html = "<h1>Title</h3><p>Body <b>bold <i>both</b> italic</i></p></div>\
                    <table>stray<tr><td><a href=/x>Cell</a></table>";
        assert_eq!(
            tree(html),
            [
                "document",
                "  heading:Title",
                "  paragraph",
                "    text:Body",
                "    text:bold",
                "    text:both",
                "    text:italic",
                "  text:stray",
                "  link:Cell",
            ]
        );
    }

    #[test]
    fn adjacent_text_is_merged() {
        // The tokenizer emits the text around a character reference as separate appends.
        // They should land in one text node, as in a browser.
        let doc = parse_document("<p>a&amp;b</p>");
        let p = doc
            .descendants(Document::ROOT)
            .into_iter()
            .find(|&id| doc.get(id).unwrap().tag() == Some("p"))
            .unwrap();
        assert_eq!(doc.get(p).unwrap().children.len(), 1);
        assert_eq!(doc.child_text(p), "a&b");
    }

    #[test]
    fn hidden_content_stays_out_of_the_tree() {
        let html = r#"<head><style>p{}</style></head>
            <template><button>Ghost</button></template>
            <!-- a comment -->
            <div aria-hidden="true"><button>Hidden</button></div>
            <noscript><p>Enable JS</p></noscript>
            <button>Shown</button>"#;
        assert_eq!(tree(html), ["document", "  button:Shown"]);
    }

    #[test]
    fn template_contents_are_detached() {
        let doc = parse_document("<template><b>x</b></template>");
        let reachable = doc.descendants(Document::ROOT);
        let template = reachable
            .iter()
            .copied()
            .find(|&id| doc.get(id).unwrap().tag() == Some("template"))
            .unwrap();
        assert!(doc.get(template).unwrap().children.is_empty());
        let b_reachable = reachable
            .iter()
            .any(|&id| doc.get(id).unwrap().tag() == Some("b"));
        assert!(!b_reachable);
    }

    #[test]
    fn keeps_scripts_in_order_with_source_intact() {
        let html = r#"<head>
            <script src="/app.js" defer></script>
            <script>
              if (a < b && c) { go(); }
            </script>
        </head>
        <body><script type="module">import x from "/x.js";</script></body>"#;
        let scripts = parse_document(html).scripts();
        assert_eq!(scripts.len(), 3);
        assert_eq!(scripts[0].src.as_deref(), Some("/app.js"));
        assert_eq!(scripts[0].source, "");
        assert!(scripts[1].source.contains("if (a < b && c) { go(); }\n"));
        assert_eq!(scripts[2].kind.as_deref(), Some("module"));
        assert_eq!(scripts[2].source, r#"import x from "/x.js";"#);
        assert!(scripts[0].node < scripts[1].node && scripts[1].node < scripts[2].node);
    }

    #[test]
    fn svg_keeps_namespace_handling() {
        // Without namespaces the tree builder would treat `<title>` inside SVG as an HTML
        // title and move it to the head. The button after the SVG must still parse.
        let html = r#"<svg viewBox="0 0 1 1"><title>Logo</title><foreignObject/></svg>
                      <button>After</button>"#;
        let doc = parse_document(html);
        let svg = doc
            .descendants(Document::ROOT)
            .into_iter()
            .find(|&id| doc.get(id).unwrap().tag() == Some("svg"))
            .unwrap();
        let children: Vec<_> = doc
            .get(svg)
            .unwrap()
            .children
            .iter()
            .map(|&c| doc.get(c).unwrap().tag().unwrap())
            .collect();
        assert_eq!(children, ["title", "foreignObject"]);
        assert_eq!(doc.get(svg).unwrap().attr("viewBox"), Some("0 0 1 1"));
        assert_eq!(
            tree(html).last().map(String::as_str),
            Some("  button:After")
        );
    }
}
