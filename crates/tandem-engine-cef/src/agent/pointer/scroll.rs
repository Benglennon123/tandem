//! The CEF side of a scroll: wheel turns over the page or a box, a jump to a share of
//! the way down, or a node brought into view.
//!
//! The box that scrolls is found once, at the start, and kept. A virtual list replaces
//! its rows as it scrolls, so the node a scroll began on may be gone after one turn.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tandem_core::action::{Percent, ScrollTo};
use tandem_core::{ActionResult, NodeRef};
use tandem_engine::EngineError;

use super::act::{join, layout_viewport, point_on, resolve};
use super::geometry::Point;
use super::mouse::MouseEvent;
use super::reply::{self, SCROLL_BOX_FN, SCROLLER_FN};
use super::wheel::{self, ScrollMetrics, Step};
use crate::agent::AgentPage;
use crate::embed::devtools::DevTools;

/// How long a scroll waits for the scrolled box to stop moving.
const SCROLL_STILL: Duration = Duration::from_millis(1_000);

/// How long a scroll waits for the box to start moving.
const SCROLL_START: Duration = Duration::from_millis(300);

/// How long the box must hold still before a turn that has not landed in full is done.
const SCROLL_HELD: Duration = Duration::from_millis(50);

/// How often a scroll reads the box after a turn: about once a frame, since most
/// turns land in one.
const SCROLL_POLL: Duration = Duration::from_millis(16);

/// How often a wheel turn that Chromium has not taken yet checks that the page is
/// still drawing. A turn on a page that draws is taken within a frame or two.
const HIDDEN_POLL: Duration = Duration::from_millis(100);

fn script(message: impl Into<String>) -> EngineError {
    EngineError::Script(message.into())
}

impl AgentPage {
    /// Scrolls the page, or the box that scrolls `target`.
    pub(in crate::agent) async fn scroll(
        &mut self,
        target: Option<&NodeRef>,
        to: ScrollTo,
        pages: Option<u32>,
        percent: Option<Percent>,
    ) -> Result<ActionResult, EngineError> {
        // Calls about the node go to its frame, and so does the wheel, at the node's
        // point in that frame's viewport. The viewport the aim falls back on is the
        // page's.
        let page = self.devtools().await?;
        let mut devtools = page.clone();
        let mut offset = Point::ORIGIN;
        let jump = match (to, percent) {
            (ScrollTo::Percent, Some(p)) => Some(p),
            (ScrollTo::Percent, _) => {
                return Err(script("to percent needs percent, from 0 to 100"));
            }
            _ => None,
        };
        let (object, note, point) = match target {
            Some(node_ref) => {
                let located = self.locate(node_ref).await?;
                devtools = self.frame_devtools(&located).await?;
                let backend = json!({ "backendNodeId": located.backend });
                if to == ScrollTo::IntoView {
                    let mut watch = self.watch().await?;
                    watch.quick();
                    devtools.call("DOM.scrollIntoViewIfNeeded", backend).await?;
                    self.settled(watch).await?;
                    return self.noted(located.note).await;
                }
                let node = resolve(&devtools, located.backend).await?;
                offset = self.frame_offset(located.session.as_deref()).await?;
                let point = point_on(&devtools, &page, located.backend, offset)
                    .await
                    .ok();
                (scroll_box(&devtools, &node).await?, located.note, point)
            }
            None if to == ScrollTo::IntoView => {
                return Err(script(
                    "into_view needs a ref. Pass the node to bring into view.",
                ));
            }
            None => (None, None, None),
        };
        let view = layout_viewport(&page).await?;
        let point = point.unwrap_or_else(|| view.centre()).minus(offset);
        let mut watch = self.watch().await?;
        watch.quick();
        let mut now = scroller(&devtools, object.as_deref(), None).await?;
        let start = now;
        if let Some(p) = jump {
            // Setting `scrollTop` fires the box's scroll event, so a virtual list renders
            // the rows it lands on.
            let top = Some(wheel::percent_top(p, now));
            now = scroller(&devtools, object.as_deref(), top).await?;
        }
        for _ in 0..wheel::turn_count(to, pages) {
            let before = now;
            let top = match wheel::next_step(to, now) {
                None => break,
                // A hidden page draws no frames, and Chromium holds wheel input for
                // the next one. Move the box itself, one turn at a time.
                Some(Step::Set(top)) => top,
                Some(Step::Wheel(turn)) => {
                    if wheel_turn(&devtools, object.as_deref(), point, turn).await? {
                        now = still(&devtools, object.as_deref(), before, turn).await?;
                        if (now.top - before.top).abs() >= 1.0 {
                            continue;
                        }
                    }
                    // The wheel landed on something that does not scroll, such as a
                    // fixed banner, or the page was hidden while the turn waited.
                    before.top + turn
                }
            };
            // Setting `scrollTop` fires the box's scroll event, with no frame needed.
            now = scroller(&devtools, object.as_deref(), Some(top)).await?;
            if (now.top - before.top).abs() < 1.0 {
                break;
            }
        }
        if let Some(top) = wheel::rest_of_the_way(to, now) {
            // The turns ran out on a long box. Top and bottom still mean the end.
            now = scroller(&devtools, object.as_deref(), Some(top)).await?;
        }
        let after = now;
        // A feed loads more once a scroll reaches its end, often after a timer.
        if wheel::reached_end(to, start, after) {
            watch.expect_late();
        }
        self.settled(watch).await?;
        let place = wheel::place_note(after, object.is_none());
        self.noted(join(note, Some(place))).await
    }
}

/// The box that scrolls `node`, or `None` for the page.
async fn scroll_box(devtools: &DevTools, node: &str) -> Result<Option<String>, EngineError> {
    let params = json!({
        "functionDeclaration": SCROLL_BOX_FN,
        "objectId": node,
    });
    let reply = devtools.call("Runtime.callFunctionOn", params).await?;
    if let Some(e) = reply.get("exceptionDetails") {
        return Err(script(format!("cannot find what scrolls the node: {e}")));
    }
    Ok(reply::returned_object(&reply))
}

/// How far `object`, a box from [`scroll_box`], or the page is scrolled. With `top`,
/// sets its `scrollTop` first.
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
    let value: Value = reply::returned(&reply).map_err(script)?;
    ScrollMetrics::from_value(&value)
        .ok_or_else(|| script("the page did not say how far it scrolled"))
}

/// Sends one wheel turn at `point`. Returns `false` if the page was hidden before
/// Chromium took it, as when its window is covered mid-turn: the turn would then wait
/// for a frame that never comes. Chromium keeps the turn and runs it once the page
/// draws again.
async fn wheel_turn(
    devtools: &DevTools,
    object: Option<&str>,
    point: Point,
    turn: f64,
) -> Result<bool, EngineError> {
    let event = MouseEvent::wheel(point, turn);
    let sent = devtools.call("Input.dispatchMouseEvent", event.params());
    tokio::pin!(sent);
    loop {
        tokio::select! {
            done = &mut sent => return done.map(|_| true),
            () = tokio::time::sleep(HIDDEN_POLL) => {
                if scroller(devtools, object, None).await?.hidden {
                    tracing::debug!("page hidden during a wheel turn");
                    return Ok(false);
                }
            }
        }
    }
}

/// Waits for a wheel turn to finish. Returns once the box has moved the whole turn,
/// or has moved and then held still for [`SCROLL_HELD`], as an animated or cut short
/// turn does. Gives up if it has not moved by [`SCROLL_START`], or at [`SCROLL_STILL`].
async fn still(
    devtools: &DevTools,
    object: Option<&str>,
    before: ScrollMetrics,
    turn: f64,
) -> Result<ScrollMetrics, EngineError> {
    let start = Instant::now();
    let mut last = before;
    let mut last_change = start;
    let mut moved = false;
    loop {
        tokio::time::sleep(SCROLL_POLL).await;
        let now = scroller(devtools, object, None).await?;
        if wheel::landed(before, turn, now) {
            return Ok(now);
        }
        if (now.top - last.top).abs() >= 0.5 {
            moved = true;
            last_change = Instant::now();
        }
        let waited = start.elapsed();
        let held = moved && last_change.elapsed() >= SCROLL_HELD;
        if held || (!moved && waited >= SCROLL_START) || waited >= SCROLL_STILL {
            return Ok(now);
        }
        last = now;
    }
}
