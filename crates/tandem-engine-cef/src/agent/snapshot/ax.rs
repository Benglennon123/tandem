//! Chromium's accessibility nodes, one tree per frame, into one tree of [`Item`]s.
//!
//! Frames are inlined under their `iframe` node. Shadow DOM is already flat in
//! Chromium's tree. Subtrees that are `aria-hidden`, `inert` or not rendered, such as
//! hidden inputs, are left out. Under an element whose text a person cannot see
//! (see `hidden.js`), only controls are kept. Containers that add nothing, such as an
//! unnamed `generic`, give their children to their parent. Text that only repeats a
//! node's name is dropped.

use std::collections::HashMap;

use serde_json::Value;

use super::cells;
use super::node::{AxNode, AxValue, Frame, holds_frame, normalize};
use super::refs::Refs;
use super::{Entry, Item};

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

/// Fields whose children are only Chromium's inner editor.
const FIELDS: &[&str] = &["textbox", "searchbox", "spinbutton"];

/// Roles that never show.
const DROPPED: &[&str] = &["InlineTextBox", "LineBreak", "ListMarker"];

/// Builds the page's items and an index of every node that has a ref. The main frame
/// comes first.
pub(crate) fn build(frames: &[&Frame], refs: &mut Refs) -> (Vec<Item>, Vec<Entry>) {
    let mut owners = HashMap::new();
    let mut indexes = Vec::new();
    for (i, frame) in frames.iter().enumerate() {
        indexes.push(refs.frame_index(&frame.id, i == 0));
        if let Some(owner) = frame.owner {
            owners.insert((frame.owner_session.clone(), owner), i);
        }
    }
    let mut walk = Walk {
        frames,
        indexes: &indexes,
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
    frames: &'a [&'a Frame],
    /// Each frame's number for its refs.
    indexes: &'a [usize],
    /// Frames by the session and `backendDOMNodeId` of the `iframe` that holds them.
    owners: &'a HashMap<(Option<String>, i64), usize>,
    refs: &'a mut Refs,
    index: Vec<Entry>,
}

impl Walk<'_> {
    /// A frame's number for its refs.
    fn index_of(&self, frame: &Frame) -> usize {
        self.frames
            .iter()
            .position(|f| std::ptr::eq(*f, frame))
            .map_or(0, |i| self.indexes[i])
    }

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
        let items = self.shown(frame, node);
        if node.backend.is_some_and(|b| frame.hidden.contains(&b)) {
            return controls_only(items);
        }
        items
    }

    /// A node's items, before text a person cannot see is left out.
    fn shown(&mut self, frame: &Frame, node: &AxNode) -> Vec<Item> {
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
            || (node.flag("focusable") && role != "RootWebArea" && !holds_frame(role));
        if !actionable && name.is_empty() && WRAPPERS.contains(&role) {
            let mut items = self.children(frame, node);
            if role == "paragraph" {
                // A paragraph's text is its own, so a card's status never runs into
                // the next card's heading.
                items
                    .iter_mut()
                    .filter(|i| i.is_text())
                    .for_each(|i| i.block = true);
            }
            return items;
        }
        let mut children = if holds_frame(role) {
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
        let options = if is_dropdown(frame, node, role) {
            fold_options(&mut children)
        } else {
            Vec::new()
        };
        let mut row_states = Vec::new();
        let folded = role == "row" && cells::all_cells(&children);
        if folded {
            if children.iter().all(|c| c.role == "columnheader") {
                row_states.push("header".to_owned());
            }
            name = children
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(" | ");
        }
        let role = match role {
            "Iframe" | "IframePresentational" => "iframe",
            "RootWebArea" => "document",
            "image" => "img",
            "MenuListOption" => "option",
            "PopUpButton" => "combobox",
            other => other,
        };
        let index = self.index_of(frame);
        let node_ref = node.backend.map(|b| self.refs.make(index, b));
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
            .filter(|v| !v.is_empty() && *v != name && !masked(v));
        let url = match node.prop("url") {
            Some(Value::String(u)) if role == "link" && !u.is_empty() => Some(u.clone()),
            _ => None,
        };
        let mut states = [row_states, states(node, role), drag_state(draggable)].concat();
        if !options.is_empty() {
            // A closed dropdown always says so, which tells the agent nothing.
            states.retain(|s| s != "expanded=false");
        }
        vec![Item {
            role: role.to_owned(),
            name,
            value,
            url,
            options,
            states,
            node_ref,
            actionable,
            cells: folded,
            near: None,
            block: false,
            children,
        }]
    }

    /// The items of the frame an `iframe` node holds.
    fn inlined(&mut self, frame: &Frame, node: &AxNode) -> Vec<Item> {
        let frames = self.frames;
        let key = node.backend.map(|b| (frame.session.clone(), b));
        match key.and_then(|k| self.owners.get(&k)) {
            Some(&i) => self.frame_children(frames[i]),
            None => Vec::new(),
        }
    }
}

/// The controls among `items` and their descendants, without the text around them,
/// for an element whose text a person cannot see. A control keeps its name, which
/// the agent needs to act on it.
fn controls_only(items: Vec<Item>) -> Vec<Item> {
    items
        .into_iter()
        .flat_map(|mut item| {
            if item.actionable {
                item.children = controls_only(item.children);
                vec![item]
            } else {
                controls_only(item.children)
            }
        })
        .collect()
}

/// The `draggable` state, for a node the agent can drag.
fn drag_state(draggable: bool) -> Vec<String> {
    if draggable {
        vec!["draggable".to_owned()]
    } else {
        Vec::new()
    }
}

/// A dropdown `<select>`, whose options Chromium lists under a `MenuListPopup`. A
/// combobox you type in, or one with its own listbox, is not one.
fn is_dropdown(frame: &Frame, node: &AxNode, role: &str) -> bool {
    matches!(role, "combobox" | "PopUpButton")
        && node.prop("editable").is_none()
        && node.child_ids.iter().any(|id| {
            frame
                .nodes
                .get(id)
                .is_some_and(|c| c.role() == "MenuListPopup")
        })
}

/// A dropdown's options as labels, the ones you can pick, in place of their lines. An
/// option is picked by label with `selectOption`, so its line and ref only cost
/// bytes. Left as they are when the list holds anything else, such as an `optgroup`.
fn fold_options(children: &mut Vec<Item>) -> Vec<String> {
    if children.is_empty() || !children.iter().all(|c| c.role == "option") {
        return Vec::new();
    }
    std::mem::take(children)
        .into_iter()
        .filter(|c| !c.states.iter().any(|s| s == "disabled"))
        .map(|c| c.name)
        .collect()
}

/// Drops label text that the next control's name already says: `Email` before a
/// textbox named `Email`, or the end of `Subtotal: $38 Promo code` before one named
/// `Promo code`. A box ticked by its label, as in `<label><input> Analytics</label>`,
/// has its label after it, so the start of the text after one goes too.
fn drop_labels(items: &mut Vec<Item>) {
    let mut i = 0;
    while i + 1 < items.len() {
        let (before, after) = items.split_at_mut(i + 1);
        let (item, next) = (&mut before[i], &mut after[0]);
        if item.is_text() && !next.name.is_empty() && !next.is_text() {
            if let Some(rest) = item.name.strip_suffix(next.name.as_str()) {
                item.name = rest.trim_end().to_owned();
            }
            if item.name.is_empty() {
                items.remove(i);
                continue;
            }
        }
        if next.is_text() && !item.name.is_empty() && LABELLED_AFTER.contains(&item.role.as_str()) {
            if let Some(rest) = next.name.strip_prefix(item.name.as_str()) {
                next.name = rest.trim_start_matches([',', ':', ' ']).to_owned();
            }
            if next.name.is_empty() {
                items.remove(i + 1);
                continue;
            }
        }
        i += 1;
    }
}

/// Controls whose label most often comes after them.
const LABELLED_AFTER: &[&str] = &["checkbox", "radio", "switch"];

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

/// Adds `item`, joining it to the text before it, unless either is a paragraph's.
fn push_merging_text(out: &mut Vec<Item>, item: Item) {
    if item.is_text()
        && !item.block
        && let Some(last) = out.last_mut()
        && last.is_text()
        && !last.block
    {
        last.name = normalize(&format!("{} {}", last.name, item.name));
        return;
    }
    out.push(item);
}

/// The states worth showing, such as `checked` or `level=2`.
/// A password field's value, which Chromium reports as one bullet per character. Not
/// passed on, so a snapshot never says even how long a password is.
fn masked(value: &str) -> bool {
    value.chars().all(|c| matches!(c, '\u{2022}' | '\u{25CF}'))
}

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
