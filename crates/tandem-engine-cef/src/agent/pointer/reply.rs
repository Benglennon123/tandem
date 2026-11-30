//! Reading the DevTools replies a pointer action needs, and the small functions it
//! runs on nodes. Pure, so it is tested without CEF.
//!
//! The functions run through `Runtime.callFunctionOn` on the target node. They are the
//! engine's own, never the agent's: there is no tool that runs page JavaScript.

use serde_json::Value;

use super::geometry::Rect;
use super::hit::AxLabel;

/// Runs on the target with a point in its frame's viewport, from the top of its
/// process. Returns the element on top at that point, or `null` when a click there
/// reaches the target: the target itself, a node inside it, or one of its labels. A
/// text node stands for its parent.
///
/// It tests with `elementFromPoint`, which brings the page's layout up to date first.
/// `DOM.getNodeForLocation` does not in a tab that is not on screen, as agent tabs
/// never are, so after a page moved it named whatever used to be at the point.
pub(crate) const HIT_FN: &str = r"function (x, y) {
  const t = this.nodeType === 3 ? this.parentElement : this;
  if (!t) return null;
  const doc = t.ownerDocument;
  try {
    for (let f = doc.defaultView.frameElement; f; f = f.ownerDocument.defaultView.frameElement) {
      const r = f.getBoundingClientRect(), s = f.ownerDocument.defaultView.getComputedStyle(f);
      x -= r.left + f.clientLeft + parseFloat(s.paddingLeft);
      y -= r.top + f.clientTop + parseFloat(s.paddingTop);
    }
  } catch (_) {}
  // The target's own shadow roots, by host. A closed one is reachable only from
  // inside it, and `elementFromPoint` stops at its host.
  const roots = new Map();
  for (let r = t.getRootNode(); r && r.host; r = r.host.getRootNode()) roots.set(r.host, r);
  let hit = doc.elementFromPoint(x, y);
  while (hit) {
    const root = hit.shadowRoot || roots.get(hit);
    if (!root) break;
    const inner = root.elementFromPoint(x, y);
    if (!inner || inner === hit) break;
    hit = inner;
  }
  if (!hit) return null;
  for (let n = hit; n; n = n.parentNode || n.host) if (n === t) return null;
  if (t.labels) for (const l of t.labels) if (l.contains(hit)) return null;
  return hit;
}";

/// Runs on a node. Returns the box that scrolls it, or `null` for the page. A scroll
/// finds the box once and keeps it, since a virtual list replaces the node it began on.
pub(crate) const SCROLL_BOX_FN: &str = r"function () {
  const page = document.scrollingElement || document.documentElement;
  const scrolls = (e) => e.scrollHeight > e.clientHeight + 1 &&
    /(auto|scroll|overlay)/.test(getComputedStyle(e).overflowY);
  let e = this.nodeType === 3 ? this.parentElement : this;
  while (e && e !== page && e !== document.body && !scrolls(e)) {
    e = e.parentElement || (e.getRootNode().host ?? null);
  }
  return !e || e === document.body || e === page ? null : e;
}";

/// Runs on a scrolling box from [`SCROLL_BOX_FN`], or the document element for the
/// page. Returns `[scrollTop, scrollHeight, clientHeight, hidden]`, where `hidden` says
/// the page is not drawing frames, as in a covered window. With a number argument, it
/// first sets `scrollTop`, and fires `scroll` at once if that moved it. Chromium fires
/// its own on the next frame, which comes late in a tab that is not on screen, so a
/// virtual list could render its new rows after the page had settled.
pub(crate) const SCROLLER_FN: &str = r"function (top) {
  const page = document.scrollingElement || document.documentElement;
  const box = this === document.documentElement || this === page ? null : this;
  if (typeof top === 'number') {
    const el = box || page, was = el.scrollTop;
    el.scrollTop = top;
    if (el.scrollTop !== was) (box || document).dispatchEvent(new Event('scroll', { bubbles: !box }));
  }
  const hidden = document.visibilityState === 'hidden';
  return box ? [box.scrollTop, box.scrollHeight, box.clientHeight, hidden]
             : [page.scrollTop, page.scrollHeight, innerHeight, hidden];
}";

/// The quads in a `DOM.getContentQuads` result.
pub(crate) fn content_quads(reply: &Value) -> Vec<Vec<f64>> {
    let Some(quads) = reply.get("quads").and_then(Value::as_array) else {
        return Vec::new();
    };
    quads.iter().filter_map(numbers).collect()
}

/// The border quad in a `DOM.getBoxModel` result.
pub(crate) fn border_quad(reply: &Value) -> Option<Vec<f64>> {
    numbers(reply.get("model")?.get("border")?)
}

/// The visible viewport from a `Page.getLayoutMetrics` result, at the origin, since
/// quads and mouse events are both relative to it.
pub(crate) fn viewport(reply: &Value) -> Option<Rect> {
    let view = reply.get("cssLayoutViewport")?;
    let n = |key: &str| view.get(key)?.as_f64().filter(|v| *v > 0.0);
    Some(Rect {
        x: 0.0,
        y: 0.0,
        width: n("clientWidth")?,
        height: n("clientHeight")?,
    })
}

/// The remote object in a `DOM.resolveNode` result.
pub(crate) fn object_id(reply: &Value) -> Option<String> {
    let id = reply.get("object")?.get("objectId")?.as_str()?;
    Some(id.to_owned())
}

/// The object a `Runtime.callFunctionOn` returned by reference. `None` for `null`.
pub(crate) fn returned_object(reply: &Value) -> Option<String> {
    let id = reply.get("result")?.get("objectId")?.as_str()?;
    Some(id.to_owned())
}

/// The value a `Runtime.callFunctionOn` or `Runtime.evaluate` returned by value, or
/// the exception's text when it threw.
pub(crate) fn returned(reply: &Value) -> Result<Value, String> {
    if let Some(e) = reply.get("exceptionDetails") {
        let text = e
            .get("exception")
            .and_then(|x| x.get("description"))
            .or_else(|| e.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("the page threw");
        return Err(text.lines().next().unwrap_or_default().to_owned());
    }
    Ok(reply
        .get("result")
        .and_then(|r| r.get("value"))
        .cloned()
        .unwrap_or(Value::Null))
}

/// The role and name of `backend` and each of its ancestors, nearest first, from an
/// `Accessibility.getPartialAXTree` result fetched with its relatives.
pub(crate) fn ax_chain(reply: &Value, backend: i64) -> Vec<AxLabel> {
    let Some(nodes) = reply.get("nodes").and_then(Value::as_array) else {
        return Vec::new();
    };
    let field = |n: &Value, key: &str| {
        n.get(key)
            .and_then(|v| v.get("value"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let by_id = |id: &str| {
        nodes
            .iter()
            .find(|n| n.get("nodeId").and_then(Value::as_str) == Some(id))
    };
    let mut chain = Vec::new();
    let mut node = nodes
        .iter()
        .find(|n| n.get("backendDOMNodeId").and_then(Value::as_i64) == Some(backend));
    while let Some(n) = node {
        if chain.len() > 64 {
            break;
        }
        chain.push(AxLabel {
            role: field(n, "role"),
            name: field(n, "name"),
        });
        node = n.get("parentId").and_then(Value::as_str).and_then(by_id);
    }
    chain
}

/// The role and name of each node an `Accessibility.queryAXTree` found, ignored nodes
/// left out.
pub(crate) fn ax_labels(reply: &Value) -> Vec<AxLabel> {
    let Some(nodes) = reply.get("nodes").and_then(Value::as_array) else {
        return Vec::new();
    };
    let field = |n: &Value, key: &str| {
        n.pointer(&format!("/{key}/value"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    nodes
        .iter()
        .filter(|n| n.get("ignored").and_then(Value::as_bool) != Some(true))
        .map(|n| AxLabel {
            role: field(n, "role"),
            name: field(n, "name"),
        })
        .collect()
}

/// The document's node in a `DOM.getDocument` result.
pub(crate) fn document_node(reply: &Value) -> Option<i64> {
    reply.pointer("/root/backendNodeId")?.as_i64()
}

fn numbers(value: &Value) -> Option<Vec<f64>> {
    value.as_array()?.iter().map(Value::as_f64).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn quads_and_boxes_read_as_numbers() {
        let reply = json!({ "quads": [[0, 0, 10, 0, 10, 10, 0, 10], ["x"]] });
        assert_eq!(content_quads(&reply).len(), 1);
        assert!(content_quads(&json!({})).is_empty());
        let model = json!({ "model": { "border": [1, 2, 3, 2, 3, 4, 1, 4] } });
        assert_eq!(border_quad(&model).map(|q| q.len()), Some(8));
        assert_eq!(border_quad(&json!({ "model": {} })), None);
    }

    #[test]
    fn the_viewport_is_the_layout_viewport_at_the_origin() {
        let metrics = json!({ "cssLayoutViewport": { "pageX": 0, "pageY": 900,
            "clientWidth": 1280, "clientHeight": 720 } });
        assert_eq!(
            viewport(&metrics),
            Some(Rect {
                x: 0.0,
                y: 0.0,
                width: 1280.0,
                height: 720.0
            })
        );
        let empty = json!({ "cssLayoutViewport": { "clientWidth": 0, "clientHeight": 720 } });
        assert_eq!(viewport(&empty), None);
    }

    #[test]
    fn objects_and_returns_are_read() {
        assert_eq!(
            object_id(&json!({ "object": { "objectId": "o1" } })).as_deref(),
            Some("o1")
        );
        assert_eq!(
            returned(&json!({ "result": { "type": "string", "value": "same" } })),
            Ok(json!("same"))
        );
        let threw = json!({ "result": {}, "exceptionDetails": { "text": "Uncaught",
            "exception": { "description": "TypeError: x is null\n    at <anonymous>" } } });
        assert_eq!(returned(&threw), Err("TypeError: x is null".to_owned()));
    }

    #[test]
    fn a_returned_object_is_its_id_and_null_is_none() {
        let box_ = json!({ "result": { "type": "object", "objectId": "b7" } });
        assert_eq!(returned_object(&box_).as_deref(), Some("b7"));
        let null = json!({ "result": { "type": "object", "subtype": "null", "value": null } });
        assert_eq!(returned_object(&null), None);
    }

    #[test]
    fn queried_nodes_and_the_document_are_read() {
        let reply = json!({ "nodes": [
            { "role": { "value": "dialog" }, "name": { "value": "Cookie consent" } },
            { "role": { "value": "dialog" }, "ignored": true },
        ] });
        let labels = ax_labels(&reply);
        assert_eq!(labels.len(), 1);
        assert_eq!(labels[0].name, "Cookie consent");
        assert_eq!(
            document_node(&json!({ "root": { "backendNodeId": 1 } })),
            Some(1)
        );
    }

    #[test]
    fn the_chain_climbs_from_the_hit_node() {
        let reply = json!({ "nodes": [
            { "nodeId": "1", "role": { "value": "RootWebArea" }, "name": { "value": "Shop" } },
            { "nodeId": "5", "parentId": "1", "role": { "value": "dialog" },
              "name": { "value": "Cookies" } },
            { "nodeId": "9", "parentId": "5", "backendDOMNodeId": 77,
              "role": { "value": "generic" } },
            { "nodeId": "10", "parentId": "9", "role": { "value": "button" } },
        ] });
        let roles: Vec<_> = ax_chain(&reply, 77).into_iter().map(|n| n.role).collect();
        assert_eq!(roles, ["generic", "dialog", "RootWebArea"]);
        assert!(ax_chain(&reply, 1).is_empty());
    }
}
