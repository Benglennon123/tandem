//! Native DOM functions: nodes, tree, attributes, text and HTML.

use super::*;

pub(super) fn node_type(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let kind = arg_id(scope, &args, 0)
        .and_then(|id| state.borrow().doc.get(id).map(|n| node_kind(&n.data)))
        .unwrap_or(-1);
    rv.set_int32(kind);
}

pub(super) fn node_kind(data: &NodeData) -> i32 {
    match data {
        NodeData::Element { .. } => 1,
        NodeData::Text(_) => 3,
        NodeData::Comment(_) => 8,
        NodeData::Document => 9,
        NodeData::Fragment => 11,
    }
}

pub(super) fn tag(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let st = state.borrow();
    match arg_id(scope, &args, 0).and_then(|id| st.doc.get(id)?.tag()) {
        Some(t) => set_str(scope, &mut rv, t),
        None => rv.set_null(),
    }
}

pub(super) fn parent(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let p = arg_id(scope, &args, 0).and_then(|id| state.borrow().doc.get(id)?.parent);
    rv.set_int32(p.and_then(|p| i32::try_from(p.0).ok()).unwrap_or(-1));
}

pub(super) fn children(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let ids = arg_id(scope, &args, 0)
        .and_then(|id| state.borrow().doc.get(id).map(|n| n.children.clone()))
        .unwrap_or_default();
    set_ids(scope, &mut rv, ids.into_iter());
}

/// Every element under the node, not including it, in document order.
pub(super) fn elements(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let Some(root) = arg_id(scope, &args, 0) else {
        return set_ids(scope, &mut rv, std::iter::empty());
    };
    let st = state.borrow();
    let ids: Vec<NodeId> = st
        .doc
        .descendants(root)
        .into_iter()
        .skip(1)
        .filter(|&id| st.doc.get(id).and_then(|n| n.tag()).is_some())
        .collect();
    drop(st);
    set_ids(scope, &mut rv, ids.into_iter());
}

pub(super) fn by_id(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let root = arg_id(scope, &args, 0).unwrap_or(Document::ROOT);
    let want = arg_str(scope, &args, 1);
    let st = state.borrow();
    let found = st
        .doc
        .descendants(root)
        .into_iter()
        .find(|&id| st.doc.get(id).and_then(|n| n.attr("id")) == Some(want.as_str()));
    rv.set_int32(found.and_then(|id| i32::try_from(id.0).ok()).unwrap_or(-1));
}

pub(super) fn contains(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let (Some(a), Some(b)) = (arg_id(scope, &args, 0), arg_id(scope, &args, 1)) else {
        return rv.set_bool(false);
    };
    rv.set_bool(state.borrow().doc.is_inclusive_ancestor(a, b));
}

/// `create(kind, value)`: 1 HTML element, 2 element keeping case, 3 text, 8 comment,
/// 11 fragment.
pub(super) fn create(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let kind = args.get(0).int32_value(scope).unwrap_or(0);
    let value = arg_str(scope, &args, 1);
    let data = match kind {
        1 => NodeData::Element {
            name: value.to_ascii_lowercase(),
            attrs: Vec::new(),
        },
        2 => NodeData::Element {
            name: value,
            attrs: Vec::new(),
        },
        3 => NodeData::Text(value),
        8 => NodeData::Comment(value),
        11 => NodeData::Fragment,
        _ => return throw(scope, "NotSupportedError", "unknown node kind"),
    };
    let id = state.borrow_mut().doc.create(data);
    rv.set_int32(i32::try_from(id.0).unwrap_or(-1));
}

/// `insert(parent, child, before)`. `before` is -1 to append. A fragment child moves
/// its children instead.
pub(super) fn insert(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let (Some(parent), Some(child)) = (arg_id(scope, &args, 0), arg_id(scope, &args, 1)) else {
        return throw(scope, "NotFoundError", "bad node");
    };
    let before = arg_id(scope, &args, 2);
    let error = {
        let mut st = state.borrow_mut();
        insert_checked(&mut st, parent, child, before).err()
    };
    if let Some((name, message)) = error {
        throw(scope, name, message);
    }
}

pub(super) fn insert_checked(
    st: &mut State,
    parent: NodeId,
    child: NodeId,
    before: Option<NodeId>,
) -> Result<(), (&'static str, &'static str)> {
    let doc = &mut st.doc;
    let (Some(p), Some(c)) = (doc.get(parent), doc.get(child)) else {
        return Err(("NotFoundError", "node is not in this document"));
    };
    if !matches!(
        p.data,
        NodeData::Element { .. } | NodeData::Document | NodeData::Fragment
    ) || matches!(c.data, NodeData::Document)
        || doc.is_inclusive_ancestor(child, parent)
    {
        return Err(("HierarchyRequestError", "the new child cannot go here"));
    }
    if let Some(b) = before {
        if doc.get(b).and_then(|n| n.parent) != Some(parent) {
            return Err((
                "NotFoundError",
                "reference node is not a child of this node",
            ));
        }
        if b == child {
            return Ok(());
        }
    }
    let moved = if matches!(c.data, NodeData::Fragment) {
        c.children.clone()
    } else {
        vec![child]
    };
    for &node in &moved {
        match before {
            Some(b) => doc.insert_before(b, node),
            None => doc.append_child(parent, node),
        }
    }
    // Scripts that land in the live document run later, like async scripts.
    if doc.is_inclusive_ancestor(Document::ROOT, parent) {
        for node in moved {
            for id in doc.descendants(node) {
                if doc.get(id).and_then(|n| n.tag()) == Some("script") && st.started.insert(id) {
                    st.pending.push_back(id);
                }
            }
        }
    }
    Ok(())
}

pub(super) fn remove(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    if let Some(id) = arg_id(scope, &args, 0)
        && state.borrow().doc.get(id).is_some()
    {
        state.borrow_mut().doc.detach(id);
    }
}

pub(super) fn get_attr(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let key = arg_str(scope, &args, 1);
    let st = state.borrow();
    match arg_id(scope, &args, 0).and_then(|id| st.doc.get(id)?.attr(&key)) {
        Some(v) => set_str(scope, &mut rv, v),
        None => rv.set_null(),
    }
}

pub(super) fn set_attr(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let key = arg_str(scope, &args, 1);
    let value = arg_str(scope, &args, 2);
    let valid = !key.is_empty()
        && !key
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '>' | '/' | '=' | '<'));
    if !valid {
        return throw(scope, "InvalidCharacterError", "bad attribute name");
    }
    if let Some(id) = arg_id(scope, &args, 0) {
        state.borrow_mut().doc.set_attr(id, &key, &value);
    }
}

pub(super) fn remove_attr(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let key = arg_str(scope, &args, 1);
    if let Some(id) = arg_id(scope, &args, 0) {
        state.borrow_mut().doc.remove_attr(id, &key);
    }
}

/// Attributes as a flat array: name, value, name, value.
pub(super) fn attrs(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let pairs = match arg_id(scope, &args, 0).and_then(|id| state.borrow().doc.get(id).cloned()) {
        Some(crate::dom::Node {
            data: NodeData::Element { attrs, .. },
            ..
        }) => attrs,
        _ => Vec::new(),
    };
    let mut values: Vec<v8::Local<'_, v8::Value>> = Vec::with_capacity(pairs.len() * 2);
    for (k, v) in &pairs {
        for s in [k, v] {
            if let Some(s) = v8::String::new(scope, s) {
                values.push(s.into());
            }
        }
    }
    rv.set(v8::Array::new_with_elements(scope, &values).into());
}

pub(super) fn text(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let st = state.borrow();
    let Some(id) = arg_id(scope, &args, 0) else {
        return rv.set_null();
    };
    let out = match st.doc.get(id).map(|n| &n.data) {
        Some(NodeData::Text(t) | NodeData::Comment(t)) => t.clone(),
        Some(_) => st.doc.raw_text(id),
        None => return rv.set_null(),
    };
    drop(st);
    set_str(scope, &mut rv, &out);
}

pub(super) fn set_text(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let value = arg_str(scope, &args, 1);
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let mut st = state.borrow_mut();
    match st.doc.get(id).map(|n| &n.data) {
        Some(NodeData::Text(_) | NodeData::Comment(_)) => st.doc.set_data(id, &value),
        Some(NodeData::Element { .. } | NodeData::Fragment) => {
            st.doc.clear_children(id);
            if !value.is_empty() {
                st.doc.append_text(id, &value);
            }
        }
        _ => {}
    }
}

pub(super) fn inner_html(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let st = state.borrow();
    let target = st.doc.template_contents(id).unwrap_or(id);
    let html = st.doc.inner_html(target);
    drop(st);
    set_str(scope, &mut rv, &html);
}

pub(super) fn outer_html(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let html = state.borrow().doc.outer_html(id);
    set_str(scope, &mut rv, &html);
}

/// Replaces a node's children with parsed HTML. Scripts in it never run, as in a browser.
pub(super) fn set_inner_html(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, _rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let html = arg_str(scope, &args, 1);
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let mut st = state.borrow_mut();
    let Some(node) = st.doc.get(id) else { return };
    let context = node.tag().unwrap_or("div").to_owned();
    let target = if context == "template" {
        st.doc.template_contents_or_create(id)
    } else {
        id
    };
    let parsed = crate::parse::parse_fragment(&html, &context);
    st.doc.clear_children(target);
    let roots = parsed
        .get(Document::ROOT)
        .map(|r| r.children.clone())
        .unwrap_or_default();
    for root in roots {
        if let Some(copy) = st.doc.import(&parsed, root) {
            st.doc.append_child(target, copy);
            let scripts: Vec<NodeId> = st
                .doc
                .descendants(copy)
                .into_iter()
                .filter(|&n| st.doc.get(n).and_then(|n| n.tag()) == Some("script"))
                .collect();
            st.started.extend(scripts);
        }
    }
}

pub(super) fn clone(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let deep = args.get(1).boolean_value(scope);
    let copy = arg_id(scope, &args, 0).and_then(|id| state.borrow_mut().doc.clone_node(id, deep));
    rv.set_int32(copy.and_then(|c| i32::try_from(c.0).ok()).unwrap_or(-1));
}

pub(super) fn template_content(scope: &mut v8::PinScope<'_, '_>, args: Args<'_>, mut rv: Ret<'_>) {
    let Some(state) = shared(scope) else { return };
    let Some(id) = arg_id(scope, &args, 0) else {
        return;
    };
    let f = state.borrow_mut().doc.template_contents_or_create(id);
    rv.set_int32(i32::try_from(f.0).unwrap_or(-1));
}
