//! Builds an accessibility tree from the lean DOM.
//!
//! Generic containers such as `div` and `span` are flattened away. Their children are
//! hoisted into the nearest meaningful ancestor. The result is what agents read.

use tandem_core::{AxNode, AxTree};

use crate::dom::{Document, NodeData, NodeId};

/// Tags whose subtree never appears in the tree.
const HIDDEN: &[&str] = &["head", "script", "style", "template", "noscript"];

/// Builds the accessibility tree for a document.
#[must_use]
pub fn build(doc: &Document) -> AxTree {
    let mut root = AxNode::new(node_ref(Document::ROOT), "document");
    let mut children = Vec::new();
    walk_children(doc, Document::ROOT, &mut children);
    root.children = children;
    AxTree { root }
}

fn node_ref(id: NodeId) -> u64 {
    id.0 as u64
}

/// Explicit `role` attribute, else the implicit role for the tag.
fn role_for(doc: &Document, id: NodeId) -> Option<String> {
    let node = doc.get(id)?;
    if let Some(role) = node.attr("role") {
        return Some(role.to_owned());
    }
    let role = match node.tag()? {
        "a" if node.attr("href").is_some() => "link",
        "button" => "button",
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => "heading",
        "input" => match node.attr("type").unwrap_or("text") {
            "checkbox" => "checkbox",
            "radio" => "radio",
            "submit" | "button" => "button",
            _ => "textbox",
        },
        "textarea" => "textbox",
        "select" => "combobox",
        "img" => "img",
        "p" => "paragraph",
        "ul" | "ol" => "list",
        "li" => "listitem",
        "nav" => "navigation",
        "main" => "main",
        "form" => "form",
        _ => return None,
    };
    Some(role.to_owned())
}

/// Accessible name: `aria-label`, then `alt`, then text content for name-from-content roles.
fn name_for(doc: &Document, id: NodeId, role: &str) -> Option<String> {
    let node = doc.get(id)?;
    if let Some(label) = node.attr("aria-label").or_else(|| node.attr("alt")) {
        return Some(label.to_owned());
    }
    if matches!(
        role,
        "link" | "button" | "heading" | "listitem" | "checkbox" | "radio"
    ) {
        let text = doc.text_content(id);
        return (!text.is_empty()).then_some(text);
    }
    node.attr("placeholder").map(str::to_owned)
}

/// Whether an inline `style` sets `display: none` or `visibility: hidden`.
///
/// There is no CSS engine, so only inline styles count. Scripts often hide things this way.
fn style_hides(style: Option<&str>) -> bool {
    let Some(style) = style else { return false };
    style.split(';').any(|decl| {
        let Some((prop, value)) = decl.split_once(':') else {
            return false;
        };
        let prop = prop.trim().to_ascii_lowercase();
        let value = value.trim().to_ascii_lowercase();
        let value = value.trim_end_matches("!important").trim();
        (prop == "display" && value == "none") || (prop == "visibility" && value == "hidden")
    })
}

fn walk_children(doc: &Document, id: NodeId, out: &mut Vec<AxNode>) {
    let Some(node) = doc.get(id) else { return };
    for &child in &node.children {
        walk(doc, child, out);
    }
}

fn walk(doc: &Document, id: NodeId, out: &mut Vec<AxNode>) {
    let Some(node) = doc.get(id) else { return };
    match &node.data {
        NodeData::Document => walk_children(doc, id, out),
        NodeData::Fragment | NodeData::Comment(_) => {}
        NodeData::Text(t) => {
            let text = t.split_whitespace().collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                let mut ax = AxNode::new(node_ref(id), "text");
                ax.name = Some(text);
                out.push(ax);
            }
        }
        NodeData::Element { name, .. } => {
            if HIDDEN.contains(&name.as_str())
                || node.attr("aria-hidden") == Some("true")
                || node.attr("hidden").is_some()
                || style_hides(node.attr("style"))
            {
                return;
            }
            match role_for(doc, id) {
                Some(role) => {
                    let mut ax = AxNode::new(node_ref(id), role.clone());
                    ax.name = name_for(doc, id, &role);
                    // Name-from-content roles already carry their text, so skip text leaves.
                    if ax.name.is_none() || !matches!(role.as_str(), "link" | "button" | "heading")
                    {
                        walk_children(doc, id, &mut ax.children);
                    }
                    out.push(ax);
                }
                None => walk_children(doc, id, out),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_generic_containers_and_names_controls() {
        let mut doc = Document::new();
        let html = doc.append_element(Document::ROOT, "html", &[]);
        let head = doc.append_element(html, "head", &[]);
        doc.append_element(head, "script", &[]);
        let body = doc.append_element(html, "body", &[]);
        let h1 = doc.append_element(body, "h1", &[]);
        doc.append_text(h1, "  Sign   in ");
        let div = doc.append_element(body, "div", &[]);
        let a = doc.append_element(div, "a", &[("href", "/help")]);
        doc.append_text(a, "Help");
        doc.append_element(div, "input", &[("type", "text"), ("aria-label", "Email")]);
        doc.append_element(div, "div", &[("aria-hidden", "true")]);
        let hidden = doc.append_element(div, "button", &[("hidden", "")]);
        doc.append_text(hidden, "Hidden");
        let styled = doc.append_element(div, "button", &[("style", "color: red; display:none")]);
        doc.append_text(styled, "Styled");

        let tree = build(&doc);
        let roles: Vec<_> = tree.root.children.iter().map(|n| n.role.as_str()).collect();
        assert_eq!(roles, ["heading", "link", "textbox"]);
        assert_eq!(tree.root.children[0].name.as_deref(), Some("Sign in"));
        assert_eq!(tree.root.children[1].name.as_deref(), Some("Help"));
        assert_eq!(tree.root.children[2].name.as_deref(), Some("Email"));
        assert!(tree.root.children[1].children.is_empty());
    }
}
