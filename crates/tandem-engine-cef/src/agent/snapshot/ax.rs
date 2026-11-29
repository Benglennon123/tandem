//! Chromium's accessibility nodes, one tree per frame, into one tree of [`Item`]s.
//!
//! Frames are inlined under their `iframe` node. Shadow DOM is already flat in
//! Chromium's tree. Subtrees that are `aria-hidden`, `inert` or not rendered, such as
//! hidden inputs, are left out. Containers that add nothing, such as an unnamed
//! `generic`, give their children to their parent. Text that only repeats a node's
//! name is dropped.

use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::Value;

use super::refs::Refs;
use super::{Entry, Item, RawPage};

/// Roles an agent can act on.
const ACTIONABLE: &[&str] = &[
    "button",
    "link",
    "textbox",
    "searchbox",
    "checkbox",
    "radio",
    "combobox",
    "listbox",
    "option",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "tab",
    "switch",
    "slider",
    "spinbutton",
    "treeitem",
    "MenuListOption",
    "PopUpButton",
    "DisclosureTriangle",
];

/// Roles that only wrap their children unless they have a name.
const WRAPPERS: &[&str] = &[
    "generic",
    "none",
    "presentation",
    "GenericContainer",
    "paragraph",
    "LabelText",
    "group",
    "Section",
    "Abbr",
    "time",
    "Ruby",
    "Pre",
    "mark",
    "strong",
    "emphasis",
    "subscript",
    "superscript",
    "code",
    "deletion",
    "insertion",
    "blockquote",
    "Canvas",
    "rowgroup",
    "MenuListPopup",
];

/// Cells, which a row folds into its name.
const CELLS: &[&str] = &["cell", "gridcell", "columnheader", "rowheader"];

/// Fields whose children are only Chromium's inner editor.
const FIELDS: &[&str] = &["textbox", "searchbox", "spinbutton"];

/// Roles that never show.
const DROPPED: &[&str] = &["InlineTextBox", "LineBreak", "ListMarker"];

/// Why a node is ignored, for the reasons that hide its whole subtree.
const HIDDEN_REASONS: &[&str] = &[
    "ariaHiddenElement",
    "ariaHiddenSubtree",
    "inertElement",
    "inertSubtree",
    "notRendered",
    "notVisible",
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AxNode {
    node_id: String,
    #[serde(default)]
    ignored: bool,
    #[serde(default)]
    ignored_reasons: Vec<Prop>,
    role: Option<AxValue>,
    name: Option<AxValue>,
    value: Option<AxValue>,
    #[serde(default)]
    properties: Vec<Prop>,
    #[serde(default)]
    child_ids: Vec<String>,
    #[serde(rename = "backendDOMNodeId")]
    backend: Option<i64>,
    parent_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AxValue {
    value: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct Prop {
    name: String,
    value: Option<AxValue>,
}

impl AxValue {
    fn text(&self) -> String {
        match &self.value {
            Some(Value::String(s)) => normalize(s),
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::Bool(b)) => b.to_string(),
            _ => String::new(),
        }
    }
}

impl AxNode {
    fn role(&self) -> &str {
        match self.role.as_ref().and_then(|r| r.value.as_ref()) {
            Some(Value::String(s)) => s,
            _ => "",
        }
    }

    fn prop(&self, name: &str) -> Option<&Value> {
        self.properties
            .iter()
            .find(|p| p.name == name)
            .and_then(|p| p.value.as_ref()?.value.as_ref())
    }

    fn flag(&self, name: &str) -> bool {
        matches!(self.prop(name), Some(Value::Bool(true)))
            || matches!(self.prop(name), Some(Value::String(s)) if s == "true")
    }

    fn hidden(&self) -> bool {
        self.ignored_reasons.iter().any(|r| {
            HIDDEN_REASONS.contains(&r.name.as_str())
                && r.value
                    .as_ref()
                    .is_none_or(|v| v.value != Some(Value::Bool(false)))
        })
    }
}

/// Collapses runs of whitespace and trims.
pub(crate) fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

struct Frame {
    id: String,
    session: Option<String>,
    index: usize,
    nodes: HashMap<String, AxNode>,
    root: Option<String>,
    draggable: HashSet<i64>,
}

/// Builds the page's items and an index of every node that has a ref.
pub(crate) fn build(raw: &RawPage, refs: &mut Refs) -> (Vec<Item>, Vec<Entry>) {
    let mut frames = Vec::new();
    let mut owners = HashMap::new();
    for (i, frame) in raw.frames.iter().enumerate() {
        let index = refs.frame_index(&frame.id, i == 0);
        let mut nodes = HashMap::new();
        let mut root = None;
        for value in &frame.nodes {
            let Ok(node) = serde_json::from_value::<AxNode>(value.clone()) else {
                continue;
            };
            if node.parent_id.is_none() && root.is_none() {
                root = Some(node.node_id.clone());
            }
            nodes.insert(node.node_id.clone(), node);
        }
        if let Some(owner) = frame.owner {
            owners.insert((frame.owner_session.clone(), owner), frames.len());
        }
        frames.push(Frame {
            id: frame.id.clone(),
            session: frame.session.clone(),
            index,
            nodes,
            root,
            draggable: frame.draggable.iter().copied().collect(),
        });
    }
    let mut walk = Walk {
        frames: &frames,
        owners: &owners,
        refs,
        index: Vec::new(),
    };
    let items = match frames.first() {
        Some(main) => walk.frame_children(main),
        None => Vec::new(),
    };
    (items, walk.index)
}

struct Walk<'a> {
    frames: &'a [Frame],
    /// Frames by the session and `backendDOMNodeId` of the `iframe` that holds them.
    owners: &'a HashMap<(Option<String>, i64), usize>,
    refs: &'a mut Refs,
    index: Vec<Entry>,
}

impl Walk<'_> {
    fn frame_children(&mut self, frame: &Frame) -> Vec<Item> {
        let Some(root) = frame.root.as_ref().and_then(|r| frame.nodes.get(r)) else {
            return Vec::new();
        };
        self.children(frame, root)
    }

    fn children(&mut self, frame: &Frame, node: &AxNode) -> Vec<Item> {
        let mut out: Vec<Item> = Vec::new();
        for id in &node.child_ids {
            if let Some(child) = frame.nodes.get(id) {
                for item in self.node(frame, child) {
                    push_merging_text(&mut out, item);
                }
            }
        }
        drop_labels(&mut out);
        out
    }

    fn node(&mut self, frame: &Frame, node: &AxNode) -> Vec<Item> {
        let draggable = node.backend.is_some_and(|b| frame.draggable.contains(&b));
        if node.ignored && node.hidden() {
            return Vec::new();
        }
        if node.ignored && !draggable {
            return self.children(frame, node);
        }
        let role = if node.ignored { "generic" } else { node.role() };
        if DROPPED.contains(&role) {
            return Vec::new();
        }
        let mut name = node.name.as_ref().map(AxValue::text).unwrap_or_default();
        if role == "StaticText" {
            if name.is_empty() {
                return Vec::new();
            }
            return vec![Item::text(name)];
        }
        let actionable = draggable
            || ACTIONABLE.contains(&role)
            || node.prop("editable").is_some()
            || (node.flag("focusable") && role != "RootWebArea" && role != "Iframe");
        if !actionable && name.is_empty() && WRAPPERS.contains(&role) {
            return self.children(frame, node);
        }
        let mut children = if role == "Iframe" {
            self.inlined(frame, node)
        } else {
            self.children(frame, node)
        };
        if actionable
            && name.is_empty()
            && WRAPPERS.contains(&role)
            && !children.is_empty()
            && children.iter().all(Item::is_text)
        {
            // An unnamed drag source or focusable wrapper is named by its text, as a
            // button would be.
            name = children
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            children.clear();
        }
        if !name.is_empty() && repeats_name(&children, &name) {
            children.clear();
        }
        if FIELDS.contains(&role) {
            children.clear();
        }
        let mut row_states = Vec::new();
        if role == "row"
            && !children.is_empty()
            && children.iter().all(|c| CELLS.contains(&c.role.as_str()))
        {
            if children.iter().all(|c| c.role == "columnheader") {
                row_states.push("header".to_owned());
            }
            name = children
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(" | ");
            children = children.into_iter().flat_map(actionable_within).collect();
        }
        let role = match role {
            "Iframe" => "iframe",
            "RootWebArea" => "document",
            "image" => "img",
            "MenuListOption" => "option",
            "PopUpButton" => "combobox",
            other => other,
        };
        let node_ref = node.backend.map(|b| self.refs.make(frame.index, b));
        if let (Some(r), Some(backend)) = (&node_ref, node.backend) {
            self.refs.remember(r, role, &name);
            self.index.push(Entry {
                node_ref: r.clone(),
                role: role.to_owned(),
                name: name.clone(),
                frame: frame.id.clone(),
                session: frame.session.clone(),
                backend,
            });
        }
        let value = node
            .value
            .as_ref()
            .map(AxValue::text)
            .filter(|v| !v.is_empty() && *v != name);
        let url = match node.prop("url") {
            Some(Value::String(u)) if role == "link" && !u.is_empty() => Some(u.clone()),
            _ => None,
        };
        vec![Item {
            role: role.to_owned(),
            name,
            value,
            url,
            states: [row_states, states(node, role), drag_state(draggable)].concat(),
            node_ref,
            actionable,
            children,
        }]
    }

    /// The items of the frame an `iframe` node holds.
    fn inlined(&mut self, frame: &Frame, node: &AxNode) -> Vec<Item> {
        let frames = self.frames;
        let key = node.backend.map(|b| (frame.session.clone(), b));
        match key.and_then(|k| self.owners.get(&k)) {
            Some(&i) => self.frame_children(&frames[i]),
            None => Vec::new(),
        }
    }
}

/// The `draggable` state, for a node the agent can drag.
fn drag_state(draggable: bool) -> Vec<String> {
    if draggable {
        vec!["draggable".to_owned()]
    } else {
        Vec::new()
    }
}

/// The actionable items in a cell, the cell itself left out.
fn actionable_within(item: Item) -> Vec<Item> {
    if item.actionable {
        return vec![item];
    }
    item.children
        .into_iter()
        .flat_map(actionable_within)
        .collect()
}

/// Drops label text that the next control's name already says: `Email` before a
/// textbox named `Email`, or the end of `Subtotal: $38 Promo code` before one named
/// `Promo code`.
fn drop_labels(items: &mut Vec<Item>) {
    let mut i = 0;
    while i + 1 < items.len() {
        let next = items[i + 1].name.clone();
        let next_is_text = items[i + 1].is_text();
        let item = &mut items[i];
        if item.is_text() && !next.is_empty() && !next_is_text {
            if let Some(rest) = item.name.strip_suffix(next.as_str()) {
                item.name = rest.trim_end().to_owned();
            }
            if item.name.is_empty() {
                items.remove(i);
                continue;
            }
        }
        i += 1;
    }
}

/// True when the children are only text that says the name again.
fn repeats_name(children: &[Item], name: &str) -> bool {
    if children.is_empty() || !children.iter().all(Item::is_text) {
        return false;
    }
    let joined = normalize(
        &children
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    );
    name.contains(&joined) || joined == name
}

/// Adds `item`, joining it to the text before it.
fn push_merging_text(out: &mut Vec<Item>, item: Item) {
    if item.is_text()
        && let Some(last) = out.last_mut()
        && last.is_text()
    {
        last.name = normalize(&format!("{} {}", last.name, item.name));
        return;
    }
    out.push(item);
}

/// The states worth showing, such as `checked` or `level=2`.
fn states(node: &AxNode, role: &str) -> Vec<String> {
    let mut out = Vec::new();
    // A combobox you type in, unlike a select.
    if role == "combobox" && node.prop("editable").is_some() {
        out.push("editable".to_owned());
    }
    let tristate = |name: &str, out: &mut Vec<String>| match node.prop(name) {
        Some(Value::String(s)) if s == "true" => out.push(name.to_owned()),
        Some(Value::String(s)) if s == "mixed" => out.push(format!("{name}=mixed")),
        Some(Value::Bool(true)) => out.push(name.to_owned()),
        _ => {}
    };
    tristate("checked", &mut out);
    tristate("pressed", &mut out);
    match node.prop("expanded") {
        Some(Value::Bool(true)) => out.push("expanded".to_owned()),
        Some(Value::Bool(false)) => out.push("expanded=false".to_owned()),
        _ => {}
    }
    for flag in ["selected", "disabled", "required", "focused", "readonly"] {
        if node.flag(flag) {
            out.push(flag.to_owned());
        }
    }
    match node.prop("invalid") {
        Some(Value::String(s)) if s != "false" => out.push("invalid".to_owned()),
        _ => {}
    }
    if role == "heading"
        && let Some(level) = node.prop("level").and_then(Value::as_i64)
    {
        out.push(format!("level={level}"));
    }
    if matches!(
        role,
        "slider" | "spinbutton" | "progressbar" | "scrollbar" | "meter"
    ) {
        for (prop, label) in [("valuemin", "min"), ("valuemax", "max")] {
            if let Some(n) = node.prop(prop).and_then(Value::as_f64) {
                out.push(format!("{label}={n}"));
            }
        }
    }
    out
}
