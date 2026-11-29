//! Reading the DevTools replies a pointer action needs, and the small functions it
//! runs on nodes. Pure, so it is tested without CEF.
//!
//! The functions run through `Runtime.callFunctionOn` on the target node. They are the
//! engine's own, never the agent's: there is no tool that runs page JavaScript.

use serde_json::Value;

use super::geometry::{Point, Rect};
use super::hit::{AxLabel, Relation};

/// Runs on the target with the node under the point as its argument. Says how the two
/// relate: `same`, `inside`, `label` or `elsewhere`. A text node stands for its parent.
pub(crate) const RELATION_FN: &str = r"function (hit) {
  const t = this.nodeType === 3 ? this.parentElement : this;
  if (hit === t) return 'same';
  for (let n = hit; n; n = n.parentNode || n.host) if (n === t) return 'inside';
  if (t.labels) for (const l of t.labels) if (l.contains(hit)) return 'label';
  return 'elsewhere';
}";

/// Runs on the target. Scrolls it to the middle of its scroll boxes, clear of the
/// sticky headers and bars at their edges, with no smooth scrolling.
pub(crate) const CENTRE_FN: &str = r"function () {
  const t = this.nodeType === 3 ? this.parentElement : this;
  t.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
}";

/// Runs on a node, or the document element for the page. Finds the box that scrolls
/// it, and returns `[scrollTop, scrollHeight, clientHeight]`. With a number argument,
/// it first sets that box's `scrollTop`.
pub(crate) const SCROLLER_FN: &str = r"function (top) {
  const page = document.scrollingElement || document.documentElement;
  const scrolls = (e) => e.scrollHeight > e.clientHeight + 1 &&
    /(auto|scroll|overlay)/.test(getComputedStyle(e).overflowY);
  let e = this.nodeType === 3 ? this.parentElement : this;
  while (e && e !== page && e !== document.body && !scrolls(e)) {
    e = e.parentElement || (e.getRootNode().host ?? null);
  }
  const box = !e || e === document.body || e === page ? null : e;
  if (typeof top === 'number') (box || page).scrollTop = top;
  return box ? [box.scrollTop, box.scrollHeight, box.clientHeight]
             : [page.scrollTop, page.scrollHeight, innerHeight];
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

/// A viewport point moved onto the document, by the layout viewport's scroll in a
/// `Page.getLayoutMetrics` result. `DOM.getNodeForLocation` takes document points.
pub(crate) fn document_point(metrics: &Value, point: Point) -> Point {
    let view = metrics.get("cssLayoutViewport");
    let n = |key: &str| {
        view.and_then(|v| v.get(key))
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite())
            .unwrap_or(0.0)
    };
    Point {
        x: point.x + n("pageX"),
        y: point.y + n("pageY"),
    }
}

/// The node in a `DOM.getNodeForLocation` result.
pub(crate) fn hit_node(reply: &Value) -> Option<i64> {
    reply.get("backendNodeId")?.as_i64()
}

/// The frame of the node in a `DOM.getNodeForLocation` result, empty when it does
/// not say.
pub(crate) fn hit_frame(reply: &Value) -> String {
    let frame = reply.get("frameId").and_then(Value::as_str);
    frame.unwrap_or_default().to_owned()
}

/// The remote object in a `DOM.resolveNode` result.
pub(crate) fn object_id(reply: &Value) -> Option<String> {
    let id = reply.get("object")?.get("objectId")?.as_str()?;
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

/// Reads what [`RELATION_FN`] returned.
pub(crate) fn relation(value: &Value) -> Relation {
    match value.as_str() {
        Some("same") => Relation::Same,
        Some("inside") => Relation::Inside,
        Some("label") => Relation::LabelFor,
        _ => Relation::Elsewhere,
    }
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
            backend: n.get("backendDOMNodeId").and_then(Value::as_i64),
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
            backend: n.get("backendDOMNodeId").and_then(Value::as_i64),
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
    fn a_hit_test_point_is_moved_by_the_scroll() {
        let metrics = json!({ "cssLayoutViewport": { "pageX": 12.5, "pageY": 275.5,
            "clientWidth": 1280, "clientHeight": 720 } });
        let p = Point {
            x: 596.75,
            y: 555.0,
        };
        assert_eq!(
            document_point(&metrics, p),
            Point {
                x: 609.25,
                y: 830.5
            }
        );
        // An unscrolled page, or metrics without a scroll, leave the point alone.
        assert_eq!(document_point(&json!({}), p), p);
    }

    #[test]
    fn hit_nodes_objects_and_returns_are_read() {
        assert_eq!(
            hit_node(&json!({ "backendNodeId": 42, "frameId": "F" })),
            Some(42)
        );
        assert_eq!(hit_frame(&json!({ "frameId": "F" })), "F");
        assert_eq!(hit_frame(&json!({})), "");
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
    fn relations_read_from_the_function() {
        assert_eq!(relation(&json!("same")), Relation::Same);
        assert_eq!(relation(&json!("inside")), Relation::Inside);
        assert_eq!(relation(&json!("label")), Relation::LabelFor);
        assert_eq!(relation(&json!("elsewhere")), Relation::Elsewhere);
        assert_eq!(relation(&Value::Null), Relation::Elsewhere);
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
