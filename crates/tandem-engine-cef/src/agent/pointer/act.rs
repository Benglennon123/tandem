//! The CEF side of pointer actions: click, hover, drag and scroll.
//!
//! Every pointer action aims the same way: scroll the node into view, take the centre
//! of its largest visible box, and check what is under that point. Then it sends
//! trusted input through `Input.dispatchMouseEvent`, which goes straight to the page.
//! It never focuses the window or app, and the chrome never sees it as the human's.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tandem_core::action::{Modifier, MouseButton, ScrollTo};
use tandem_core::{ActionResult, NodeRef};
use tandem_engine::EngineError;

use super::drag::{Drag, DragStep, drag_params, intercepted_data};
use super::geometry::{Point, Rect, target_point};
use super::hit::{self, Relation};
use super::mouse::{self, MouseEvent, MouseKind, modifier_mask};
use super::reply::{self, CENTRE_FN, RELATION_FN, SCROLLER_FN};
use super::wheel::{self, ScrollMetrics};
use crate::agent::AgentPage;
use crate::agent::snapshot::refs::Located;
use crate::embed::devtools::DevTools;

/// How long a drag waits, before releasing the button, for Chromium to report an
/// HTML5 drag it has not reported yet.
const DRAG_START: Duration = Duration::from_millis(150);

/// How long a scroll waits for the scrolled box to stop moving.
const SCROLL_STILL: Duration = Duration::from_millis(1_000);

/// How long a scroll waits for the box to start moving.
const SCROLL_START: Duration = Duration::from_millis(300);

/// How often a scroll checks whether the box has stopped.
const SCROLL_POLL: Duration = Duration::from_millis(50);

fn script(message: impl Into<String>) -> EngineError {
    EngineError::Script(message.into())
}

/// A located node and the point to aim at on it.
struct Aim {
    located: Located,
    point: Point,
}

impl AgentPage {
    /// Clicks `target`.
    pub(in crate::agent) async fn click(
        &mut self,
        target: &NodeRef,
        button: MouseButton,
        count: u8,
        modifiers: &[Modifier],
    ) -> Result<ActionResult, EngineError> {
        let aim = self.aim(target, true).await?;
        let events = mouse::click(aim.point, button, count, modifier_mask(modifiers));
        self.send(events, aim.located.note).await
    }

    /// Moves the mouse over `target`.
    pub(in crate::agent) async fn hover(
        &mut self,
        target: &NodeRef,
    ) -> Result<ActionResult, EngineError> {
        let aim = self.aim(target, true).await?;
        self.send(mouse::hover(aim.point), aim.located.note).await
    }

    /// Drags `from` onto `to`.
    pub(in crate::agent) async fn drag(
        &mut self,
        from: &NodeRef,
        to: &NodeRef,
    ) -> Result<ActionResult, EngineError> {
        let source = self.aim(from, true).await?;
        // Aim at the target without scrolling, so the source stays where it was.
        let drop = self.aim(to, false).await?;
        let devtools = self.devtools().await?;
        let watch = self.watch().await?;
        let mut events = devtools.events()?;
        let mut drag = Drag::new(source.point, drop.point);
        let mut data = Value::Null;
        let mut failed = None;
        while let Some(step) = drag.next() {
            let sent = match step {
                DragStep::Intercept(on) => {
                    devtools
                        .call("Input.setInterceptDrags", json!({ "enabled": on }))
                        .await
                }
                DragStep::Mouse(event) => {
                    if event.kind == MouseKind::Released && !drag.is_html5() {
                        let deadline = Instant::now() + DRAG_START;
                        if let Some(d) = wait_for_drag(&mut events, deadline).await {
                            data = d;
                            drag.intercepted();
                            continue;
                        }
                    }
                    let sent = devtools
                        .call("Input.dispatchMouseEvent", event.params())
                        .await;
                    if event.kind == MouseKind::Moved && event.buttons != 0 && !drag.is_html5() {
                        let found = std::iter::from_fn(|| events.try_recv().ok())
                            .find_map(|e| intercepted_data(&e.method, &e.params));
                        if let Some(d) = found {
                            data = d;
                            drag.intercepted();
                        }
                    }
                    sent
                }
                DragStep::Drag(kind, at) => {
                    let params = drag_params(kind, at, &data);
                    devtools.call("Input.dispatchDragEvent", params).await
                }
            };
            if let Err(error) = sent {
                failed = Some(error);
                break;
            }
        }
        if let Some(error) = failed {
            // Never leave interception on, or the human's own drags stop working.
            let off = json!({ "enabled": false });
            let _ = devtools.call("Input.setInterceptDrags", off).await;
            return Err(error);
        }
        tracing::debug!(html5 = drag.is_html5(), "drag sent");
        self.settled(watch).await?;
        self.noted(join(source.located.note, drop.located.note))
            .await
    }

    /// Scrolls the page, or the box that scrolls `target`.
    pub(in crate::agent) async fn scroll(
        &mut self,
        target: Option<&NodeRef>,
        to: ScrollTo,
        pages: Option<u32>,
    ) -> Result<ActionResult, EngineError> {
        let devtools = self.devtools().await?;
        let (object, note, point) = match target {
            Some(node_ref) => {
                let located = self.locate(node_ref).await?;
                let backend = json!({ "backendNodeId": located.backend });
                if to == ScrollTo::IntoView {
                    let watch = self.watch().await?;
                    devtools.call("DOM.scrollIntoViewIfNeeded", backend).await?;
                    self.settled(watch).await?;
                    return self.noted(located.note).await;
                }
                let object = resolve(&devtools, located.backend).await?;
                let point = self.point_on(&devtools, located.backend).await.ok();
                (Some(object), located.note, point)
            }
            None if to == ScrollTo::IntoView => {
                return Err(script(
                    "into_view needs a ref. Pass the node to bring into view.",
                ));
            }
            None => (None, None, None),
        };
        let view = layout_viewport(&devtools).await?;
        let point = point.unwrap_or_else(|| view.centre());
        let watch = self.watch().await?;
        let mut now = scroller(&devtools, object.as_deref(), None).await?;
        for _ in 0..wheel::turn_count(to, pages) {
            let Some(turn) = wheel::next_turn(to, now) else {
                break;
            };
            let event = MouseEvent::wheel(point, turn);
            devtools
                .call("Input.dispatchMouseEvent", event.params())
                .await?;
            let before = now;
            now = still(&devtools, object.as_deref(), before).await?;
            if (now.top - before.top).abs() < 1.0 {
                // The wheel landed on something that does not scroll, such as a fixed
                // banner. Move the box itself, which still fires its scroll events.
                let top = Some(before.top + turn);
                now = scroller(&devtools, object.as_deref(), top).await?;
                if (now.top - before.top).abs() < 1.0 {
                    break;
                }
            }
        }
        let after = now;
        self.settled(watch).await?;
        let place = if after.scrollable() {
            format!("scrolled to {}%", after.percent())
        } else {
            "nothing to scroll here".to_owned()
        };
        self.noted(join(note, Some(place))).await
    }

    /// Locates `target`, brings it into view if `reveal`, and finds the point to aim
    /// at. Fails with `Obscured` when something else is on top of that point.
    async fn aim(&mut self, target: &NodeRef, reveal: bool) -> Result<Aim, EngineError> {
        let located = self.locate(target).await?;
        let devtools = self.devtools().await?;
        if reveal {
            let backend = json!({ "backendNodeId": located.backend });
            if let Err(error) = devtools.call("DOM.scrollIntoViewIfNeeded", backend).await {
                tracing::debug!(%error, "scroll into view failed");
            }
        }
        let no_box = |_| {
            script(format!(
                "{target} has no visible box. Take a new snapshot, or scroll to it first."
            ))
        };
        let point = self
            .point_on(&devtools, located.backend)
            .await
            .map_err(no_box)?;
        match self.check_hit(&devtools, &located, point).await {
            Err(EngineError::Obscured { .. }) if reveal => {}
            checked => return checked.map(|()| Aim { located, point }),
        }
        // Something is on top. A sticky header or a bar at the edge of the view is
        // cleared by bringing the target to the middle, so try once more from there.
        let object = resolve(&devtools, located.backend).await?;
        let params = json!({ "functionDeclaration": CENTRE_FN, "objectId": object });
        devtools.call("Runtime.callFunctionOn", params).await?;
        let point = self
            .point_on(&devtools, located.backend)
            .await
            .map_err(no_box)?;
        self.check_hit(&devtools, &located, point).await?;
        Ok(Aim { located, point })
    }

    /// The centre of a node's largest box in the viewport.
    async fn point_on(&self, devtools: &DevTools, backend: i64) -> Result<Point, EngineError> {
        let node = json!({ "backendNodeId": backend });
        let mut quads = match devtools.call("DOM.getContentQuads", node.clone()).await {
            Ok(r) => reply::content_quads(&r),
            Err(_) => Vec::new(),
        };
        if quads.is_empty() {
            let model = devtools.call("DOM.getBoxModel", node).await?;
            quads.extend(reply::border_quad(&model));
        }
        let view = layout_viewport(devtools).await?;
        target_point(&quads, view).ok_or_else(|| script("no visible box"))
    }

    /// Checks that the node under `point` is the target, inside it or its label.
    async fn check_hit(
        &self,
        devtools: &DevTools,
        located: &Located,
        point: Point,
    ) -> Result<(), EngineError> {
        // `getNodeForLocation` takes a point on the document, in whole pixels, while
        // the aim is a point in the viewport. Off by the scroll, it tests the wrong
        // node on any scrolled page.
        let metrics = devtools.call("Page.getLayoutMetrics", Value::Null).await?;
        let on_page = reply::document_point(&metrics, point);
        let at = json!({ "x": on_page.x.round(), "y": on_page.y.round() });
        let found = devtools.call("DOM.getNodeForLocation", at).await.ok();
        let Some(hit) = found.as_ref().and_then(reply::hit_node) else {
            // Nothing to compare with. The click goes ahead.
            return Ok(());
        };
        if hit == located.backend || self.is_frame_owner(devtools, located, hit).await {
            return Ok(());
        }
        let target = resolve(devtools, located.backend).await?;
        let other = resolve(devtools, hit).await?;
        let params = json!({
            "functionDeclaration": RELATION_FN,
            "objectId": target,
            "arguments": [{ "objectId": other }],
            "returnByValue": true,
        });
        let reply = devtools.call("Runtime.callFunctionOn", params).await?;
        let relation = reply::returned(&reply)
            .map(|v| reply::relation(&v))
            .unwrap_or(Relation::Elsewhere);
        if relation != Relation::Elsewhere {
            return Ok(());
        }
        let tree = devtools
            .call(
                "Accessibility.getPartialAXTree",
                json!({ "backendNodeId": hit, "fetchRelatives": true }),
            )
            .await
            .unwrap_or(Value::Null);
        let chain = reply::ax_chain(&tree, hit);
        let dialogs = if hit::is_vague(&chain) {
            open_dialogs(devtools).await
        } else {
            Vec::new()
        };
        let frame = found.as_ref().map(reply::hit_frame).unwrap_or_default();
        let Err(c) = hit::check(relation, &chain, &dialogs) else {
            return Ok(());
        };
        let at = c.backend.and_then(|b| self.refs.ref_in(&frame, b));
        let mut controls = Vec::new();
        if let (Some(backend), true) = (c.backend, hit::holds_controls(&c.by)) {
            for role in hit::WAYS_OUT {
                let query = json!({ "backendNodeId": backend, "role": role });
                if let Ok(found) = devtools.call("Accessibility.queryAXTree", query).await {
                    controls.extend(reply::ax_labels(&found));
                }
            }
        }
        Err(EngineError::Obscured {
            by: c.by,
            name: c.name,
            at,
            controls: hit::control_lines(&controls, |b| self.refs.ref_in(&frame, b)),
        })
    }

    /// Whether `hit` is the frame element that holds the target's frame. The hit test
    /// may stop there, and the click still reaches the frame's content.
    async fn is_frame_owner(&self, devtools: &DevTools, located: &Located, hit: i64) -> bool {
        let owner = devtools
            .call("DOM.getFrameOwner", json!({ "frameId": located.frame }))
            .await;
        owner.ok().and_then(|o| o.get("backendNodeId")?.as_i64()) == Some(hit)
    }

    /// Sends mouse events, waits for the page to settle, and returns the result.
    pub(in crate::agent) async fn send(
        &mut self,
        events: Vec<MouseEvent>,
        note: Option<String>,
    ) -> Result<ActionResult, EngineError> {
        let devtools = self.devtools().await?;
        let watch = self.watch().await?;
        for event in events {
            devtools
                .call("Input.dispatchMouseEvent", event.params())
                .await?;
        }
        self.settled(watch).await?;
        self.noted(note).await
    }

    /// The page's result, with a note.
    pub(in crate::agent) async fn noted(
        &mut self,
        note: Option<String>,
    ) -> Result<ActionResult, EngineError> {
        let mut result = self.result().await?;
        result.note = note;
        Ok(result)
    }
}

/// Joins two notes into one line.
fn join(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{a}. {b}")),
        (a, b) => a.or(b),
    }
}

/// Waits until `deadline` for Chromium to report an HTML5 drag, and returns its data.
async fn wait_for_drag(
    events: &mut tokio::sync::broadcast::Receiver<crate::embed::devtools::Event>,
    deadline: Instant,
) -> Option<Value> {
    let left = deadline.saturating_duration_since(Instant::now());
    let found = async {
        loop {
            match events.recv().await {
                Ok(e) => {
                    if let Some(data) = intercepted_data(&e.method, &e.params) {
                        return Some(data);
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return None,
            }
        }
    };
    tokio::time::timeout(left, found).await.ok().flatten()
}

/// The dialogs open on the page, for naming what a backdrop belongs to.
async fn open_dialogs(devtools: &DevTools) -> Vec<hit::AxLabel> {
    let Some(root) = devtools
        .call("DOM.getDocument", json!({ "depth": 0 }))
        .await
        .ok()
        .as_ref()
        .and_then(reply::document_node)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for role in ["alertdialog", "dialog"] {
        let query = json!({ "backendNodeId": root, "role": role });
        if let Ok(found) = devtools.call("Accessibility.queryAXTree", query).await {
            out.extend(reply::ax_labels(&found));
        }
    }
    out
}

/// The viewport from `Page.getLayoutMetrics`.
async fn layout_viewport(devtools: &DevTools) -> Result<Rect, EngineError> {
    let metrics = devtools.call("Page.getLayoutMetrics", Value::Null).await?;
    reply::viewport(&metrics).ok_or_else(|| script("the page has no viewport"))
}

/// A remote object for a node, for `Runtime.callFunctionOn`.
async fn resolve(devtools: &DevTools, backend: i64) -> Result<String, EngineError> {
    let reply = devtools
        .call("DOM.resolveNode", json!({ "backendNodeId": backend }))
        .await?;
    reply::object_id(&reply).ok_or_else(|| script("the node is gone"))
}

/// How far the box that scrolls `object` (or the page) is scrolled. With `top`, sets
/// its `scrollTop` first.
async fn scroller(
    devtools: &DevTools,
    object: Option<&str>,
    top: Option<f64>,
) -> Result<ScrollMetrics, EngineError> {
    let arg = top.map_or(json!({}), |t| json!({ "value": t }));
    let reply = match object {
        Some(id) => {
            let params = json!({
                "functionDeclaration": SCROLLER_FN,
                "objectId": id,
                "arguments": [arg],
                "returnByValue": true,
            });
            devtools.call("Runtime.callFunctionOn", params).await?
        }
        None => {
            let top = top.map_or("undefined".to_owned(), |t| t.to_string());
            let expression = format!("({SCROLLER_FN}).call(document.documentElement, {top})");
            let params = json!({ "expression": expression, "returnByValue": true });
            devtools.call("Runtime.evaluate", params).await?
        }
    };
    let value = reply::returned(&reply).map_err(script)?;
    ScrollMetrics::from_value(&value)
        .ok_or_else(|| script("the page did not say how far it scrolled"))
}

/// Waits for the box to stop moving after wheel turns, which may animate. Returns once
/// it has moved and then held still for a poll, or if it has not moved by
/// [`SCROLL_START`], or at [`SCROLL_STILL`].
async fn still(
    devtools: &DevTools,
    object: Option<&str>,
    before: ScrollMetrics,
) -> Result<ScrollMetrics, EngineError> {
    let start = Instant::now();
    let mut last = before;
    let mut moved = false;
    loop {
        tokio::time::sleep(SCROLL_POLL).await;
        let now = scroller(devtools, object, None).await?;
        let changed = (now.top - last.top).abs() >= 0.5;
        moved |= changed;
        let waited = start.elapsed();
        if (moved && !changed) || (!moved && waited >= SCROLL_START) || waited >= SCROLL_STILL {
            return Ok(now);
        }
        last = now;
    }
}
