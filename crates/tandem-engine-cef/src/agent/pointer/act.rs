//! The CEF side of pointer actions: click, hover and drag. `scroll` has its own file.
//!
//! Every pointer action aims the same way: scroll the node into view, take the centre
//! of its largest visible box, and check what is under that point. Then it sends
//! trusted input through `Input.dispatchMouseEvent`. A node in an out-of-process frame
//! is found, checked and clicked through that frame's session, at its point in the
//! frame's own viewport. Sent to the page instead, Chromium routes the input by a hit
//! test of the frames it has drawn, which lags in an agent's tab that is never on
//! screen, and can give a press to the page and its release to the frame.
//! It never focuses the window or app, and the chrome never sees it as the human's.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tandem_core::action::{Modifier, MouseButton};
use tandem_core::trail::MarkShape;
use tandem_core::{ActionResult, NodeRef};
use tandem_engine::EngineError;

use super::drag::{Drag, DragStep, drag_params, intercepted_data};
use super::geometry::{Point, Rect, shift, target_point};
use super::hit;
use super::mouse::{self, MouseEvent, MouseKind, modifier_mask};
use super::reply::{self, HIT_FN};
use crate::agent::AgentPage;
use crate::agent::snapshot::refs::Located;
use crate::embed::devtools::DevTools;

/// How long a drag waits, before releasing the button, for Chromium to report an
/// HTML5 drag it has not reported yet.
const DRAG_START: Duration = Duration::from_millis(150);

fn script(message: impl Into<String>) -> EngineError {
    EngineError::Script(message.into())
}

/// A located node and the point to aim at on it.
struct Aim {
    located: Located,
    /// In the page's viewport.
    point: Point,
    /// Where the viewport of the node's frame sits in the page's.
    offset: Point,
    /// The node's frame, where mouse input for it goes.
    devtools: DevTools,
}

impl Aim {
    /// The point in the viewport of the node's frame.
    fn local(&self) -> Point {
        self.point.minus(self.offset)
    }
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
        let note = self.press(target, button, count, modifiers).await?;
        self.noted(note).await
    }

    /// Clicks `target` and waits for the page to settle, but leaves the result unread,
    /// so an action made of several clicks reports every change at its end. Returns
    /// the target's note.
    pub(in crate::agent) async fn press(
        &mut self,
        target: &NodeRef,
        button: MouseButton,
        count: u8,
        modifiers: &[Modifier],
    ) -> Result<Option<String>, EngineError> {
        let aim = match self.aim(target, true).await {
            Ok(aim) => aim,
            // An option of a dropdown select has no box. Choose it instead.
            Err(error) => return self.click_option(target).await?.ok_or(error),
        };
        self.aimed_at(&aim.located, MarkShape::Ring);
        let events = mouse::click(aim.local(), button, count, modifier_mask(modifiers));
        self.send_mouse(&aim.devtools, events).await?;
        Ok(aim.located.note)
    }

    /// Moves the mouse over `target`.
    pub(in crate::agent) async fn hover(
        &mut self,
        target: &NodeRef,
    ) -> Result<ActionResult, EngineError> {
        let note = self.point_at(target).await?;
        self.noted(note).await
    }

    /// Moves the mouse over `target` and waits for the page to settle, leaving the
    /// result unread, as [`Self::press`] does.
    pub(in crate::agent) async fn point_at(
        &mut self,
        target: &NodeRef,
    ) -> Result<Option<String>, EngineError> {
        let aim = self.aim(target, true).await?;
        self.aimed_at(&aim.located, MarkShape::Ring);
        self.send_mouse(&aim.devtools, mouse::hover(aim.local()))
            .await?;
        Ok(aim.located.note)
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
        self.aimed_at(&drop.located, MarkShape::Ring);
        let devtools = self.devtools().await?;
        let mut watch = self.watch().await?;
        watch.quick();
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

    /// Locates `target`, brings it into view if `reveal`, and finds the point to aim
    /// at. Fails with `Obscured` when something else is on top of that point.
    async fn aim(&mut self, target: &NodeRef, reveal: bool) -> Result<Aim, EngineError> {
        let mut located = self.locate(target).await?;
        let page = self.devtools().await?;
        let mut devtools = self.frame_devtools(&located).await?;
        if reveal {
            let backend = json!({ "backendNodeId": located.backend });
            if let Err(error) = devtools.call("DOM.scrollIntoViewIfNeeded", backend).await {
                tracing::debug!(%error, "scroll into view failed");
            }
        }
        let mut offset = self.frame_offset(located.session.as_deref()).await?;
        let mut point = point_on(&devtools, &page, located.backend, offset).await;
        if point.is_err() && reveal {
            // A virtual list redraws on that scroll and can replace the node, so find
            // it again by its role and name.
            tracing::debug!(%target, "no box after scrolling, locating again");
            located = self.locate(target).await?;
            devtools = self.frame_devtools(&located).await?;
            offset = self.frame_offset(located.session.as_deref()).await?;
            point = point_on(&devtools, &page, located.backend, offset).await;
        }
        let point = point.map_err(|_| {
            script(format!(
                "{target} has no visible box. Take a new snapshot, or scroll to it first."
            ))
        })?;
        // The frame tests the point in its own viewport.
        self.check_hit(&devtools, &located, point.minus(offset))
            .await?;
        Ok(Aim {
            located,
            point,
            offset,
            devtools,
        })
    }

    /// Checks that a click at `point` reaches the target: the element on top there is
    /// the target, inside it, its label or a copy of it drawn again. `devtools` and `point` are the target
    /// frame's.
    async fn check_hit(
        &self,
        devtools: &DevTools,
        located: &Located,
        point: Point,
    ) -> Result<(), EngineError> {
        let target = resolve(devtools, located.backend).await?;
        let params = json!({
            "functionDeclaration": HIT_FN,
            "objectId": target,
            "arguments": [{ "value": point.x }, { "value": point.y }],
        });
        // No answer means nothing to compare with, so the click goes ahead.
        let Some(other) = devtools
            .call("Runtime.callFunctionOn", params)
            .await
            .ok()
            .as_ref()
            .and_then(reply::returned_object)
        else {
            return Ok(());
        };
        let hit = devtools
            .call("DOM.describeNode", json!({ "objectId": other }))
            .await
            .ok()
            .and_then(|n| n.pointer("/node/backendNodeId")?.as_i64());
        let chain = match hit {
            Some(hit) => {
                let tree = devtools
                    .call(
                        "Accessibility.getPartialAXTree",
                        json!({ "backendNodeId": hit, "fetchRelatives": true }),
                    )
                    .await
                    .unwrap_or(Value::Null);
                reply::ax_chain(&tree, hit)
            }
            None => Vec::new(),
        };
        if hit::is_redrawn(&chain, &located.role, &located.name) {
            tracing::debug!(role = %located.role, "target redrawn under the point, clicking the copy");
            return Ok(());
        }
        let dialogs = if hit::is_vague(&chain) {
            open_dialogs(devtools).await
        } else {
            Vec::new()
        };
        let c = hit::covering(&chain, &dialogs);
        Err(EngineError::Obscured {
            by: c.by,
            name: c.name,
            inside: String::new(),
        })
    }

    /// Sends mouse events, waits for the page to settle, and returns the result.
    pub(in crate::agent) async fn send(
        &mut self,
        events: Vec<MouseEvent>,
        note: Option<String>,
    ) -> Result<ActionResult, EngineError> {
        let page = self.devtools().await?;
        self.send_mouse(&page, events).await?;
        self.noted(note).await
    }

    /// Sends mouse events to `devtools`, the page or a frame, in its own viewport,
    /// and waits for the page to settle.
    async fn send_mouse(
        &mut self,
        devtools: &DevTools,
        events: Vec<MouseEvent>,
    ) -> Result<(), EngineError> {
        let mut watch = self.watch().await?;
        if mouse::presses(&events) {
            watch.quick();
        }
        for event in events {
            devtools
                .call("Input.dispatchMouseEvent", event.params())
                .await?;
        }
        self.settled(watch).await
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
pub(super) fn join(a: Option<String>, b: Option<String>) -> Option<String> {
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

/// The centre of a node's largest box in the page's viewport. `devtools` is the
/// node's frame, `page` the page, and `offset` where the frame's viewport sits in the
/// page's.
pub(super) async fn point_on(
    devtools: &DevTools,
    page: &DevTools,
    backend: i64,
    offset: Point,
) -> Result<Point, EngineError> {
    let node = json!({ "backendNodeId": backend });
    let mut quads = match devtools.call("DOM.getContentQuads", node.clone()).await {
        Ok(r) => reply::content_quads(&r),
        Err(_) => Vec::new(),
    };
    if quads.is_empty() {
        let model = devtools.call("DOM.getBoxModel", node).await?;
        quads.extend(reply::border_quad(&model));
    }
    let quads: Vec<Vec<f64>> = quads.iter().map(|q| shift(q, offset)).collect();
    let view = layout_viewport(page).await?;
    target_point(&quads, view).ok_or_else(|| script("no visible box"))
}

/// The viewport from `Page.getLayoutMetrics`.
pub(super) async fn layout_viewport(devtools: &DevTools) -> Result<Rect, EngineError> {
    let metrics = devtools.call("Page.getLayoutMetrics", Value::Null).await?;
    reply::viewport(&metrics).ok_or_else(|| script("the page has no viewport"))
}

/// A remote object for a node, for `Runtime.callFunctionOn`.
pub(super) async fn resolve(devtools: &DevTools, backend: i64) -> Result<String, EngineError> {
    let reply = devtools
        .call("DOM.resolveNode", json!({ "backendNodeId": backend }))
        .await?;
    reply::object_id(&reply).ok_or_else(|| script("the node is gone"))
}
