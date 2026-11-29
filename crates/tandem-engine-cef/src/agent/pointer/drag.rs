//! The steps of a drag from one node to another.
//!
//! A drag starts the same way for both kinds of page: turn on drag interception, press
//! the left button over the source, and move towards the target in a few steps. If the
//! page starts an HTML5 drag, Chromium reports `Input.dragIntercepted` with the drag
//! data instead of running its own drag loop. The driver then calls
//! [`Drag::intercepted`], and the rest is `Input.dispatchDragEvent` calls at the target
//! with that data: enter, over, drop. If no drag starts, the page handles pointer
//! events itself, as sliders and canvas boards do, so the moves continue to the target
//! and the button comes up there.

use std::collections::VecDeque;

use super::geometry::Point;
use serde_json::{Value, json};
use tandem_core::action::MouseButton;

use super::mouse::{MouseEvent, button_mask};

/// Moves from source to target after the first nudge. Enough for pages that track the
/// pointer to see it travel.
pub(crate) const MOVES: u32 = 5;

/// How far the first move goes, in CSS pixels. Past Chromium's drag threshold, so an
/// HTML5 drag starts before the pointer leaves the source.
const NUDGE: f64 = 8.0;

/// An `Input.dispatchDragEvent` type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragKind {
    /// The drag enters the target.
    Enter,
    /// The drag moves over the target.
    Over,
    /// The data drops on the target.
    Drop,
}

impl DragKind {
    /// The DevTools name for the `type` parameter.
    pub(crate) fn cdp_name(self) -> &'static str {
        match self {
            DragKind::Enter => "dragEnter",
            DragKind::Over => "dragOver",
            DragKind::Drop => "drop",
        }
    }
}

/// The `Input.dispatchDragEvent` parameters for a drag event at `at`, with the drag
/// data from `Input.dragIntercepted`.
pub(crate) fn drag_params(kind: DragKind, at: Point, data: &Value) -> Value {
    json!({ "type": kind.cdp_name(), "x": at.x, "y": at.y, "data": data, "modifiers": 0 })
}

/// The drag data in an `Input.dragIntercepted` event.
pub(crate) fn intercepted_data(method: &str, params: &Value) -> Option<Value> {
    (method == "Input.dragIntercepted").then(|| params.get("data").cloned())?
}

/// One thing for the driver to send.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum DragStep {
    /// `Input.setInterceptDrags` with this value.
    Intercept(bool),
    /// `Input.dispatchMouseEvent`. After a move with the button held, the driver
    /// checks for `Input.dragIntercepted`.
    Mouse(MouseEvent),
    /// `Input.dispatchDragEvent` at this point, with the intercepted drag data.
    Drag(DragKind, Point),
}

/// A drag in progress. Call [`Drag::next`] until it returns `None`.
#[derive(Debug, Clone)]
pub(crate) struct Drag {
    to: Point,
    steps: VecDeque<DragStep>,
    html5: bool,
}

impl Drag {
    /// Plans a drag from `from` to `to`.
    pub(crate) fn new(from: Point, to: Point) -> Drag {
        let left = MouseButton::Left;
        let held = button_mask(left);
        let mut steps = VecDeque::new();
        steps.push_back(DragStep::Intercept(true));
        steps.push_back(DragStep::Mouse(MouseEvent::moved(from, 0, 0)));
        steps.push_back(DragStep::Mouse(MouseEvent::pressed(from, left, 1, 0)));
        steps.push_back(DragStep::Mouse(MouseEvent::moved(nudge(from, to), held, 0)));
        for i in 1..=MOVES {
            let at = from.lerp(to, f64::from(i) / f64::from(MOVES));
            steps.push_back(DragStep::Mouse(MouseEvent::moved(at, held, 0)));
        }
        steps.push_back(DragStep::Mouse(MouseEvent::released(to, left, 1, 0)));
        steps.push_back(DragStep::Intercept(false));
        Drag {
            to,
            steps,
            html5: false,
        }
    }

    /// The next step, or `None` when the drag is done.
    pub(crate) fn next(&mut self) -> Option<DragStep> {
        self.steps.pop_front()
    }

    /// Whether the page started an HTML5 drag.
    pub(crate) fn is_html5(&self) -> bool {
        self.html5
    }

    /// Chromium reported `Input.dragIntercepted`. The remaining moves are dropped and
    /// the drag finishes with drag events at the target. Later calls do nothing.
    pub(crate) fn intercepted(&mut self) {
        if self.html5 {
            return;
        }
        self.html5 = true;
        let to = self.to;
        self.steps.clear();
        for kind in [DragKind::Enter, DragKind::Over, DragKind::Drop] {
            self.steps.push_back(DragStep::Drag(kind, to));
        }
        let up = MouseEvent::released(to, MouseButton::Left, 1, 0);
        self.steps.push_back(DragStep::Mouse(up));
        self.steps.push_back(DragStep::Intercept(false));
    }
}

/// A point [`NUDGE`] pixels from `from` towards `to`, or `to` itself when it is nearer.
fn nudge(from: Point, to: Point) -> Point {
    let dist = (to.x - from.x).hypot(to.y - from.y);
    if dist <= NUDGE {
        return to;
    }
    from.lerp(to, NUDGE / dist)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::pointer::mouse::MouseKind;

    const FROM: Point = Point { x: 0.0, y: 0.0 };
    const TO: Point = Point { x: 100.0, y: 0.0 };

    fn drain(drag: &mut Drag) -> Vec<DragStep> {
        std::iter::from_fn(|| drag.next()).collect()
    }

    #[test]
    fn a_pointer_drag_moves_all_the_way_then_releases() {
        let steps = drain(&mut Drag::new(FROM, TO));
        assert_eq!(steps.first(), Some(&DragStep::Intercept(true)));
        assert_eq!(steps.last(), Some(&DragStep::Intercept(false)));
        let moves: Vec<_> = steps
            .iter()
            .filter_map(|s| match s {
                DragStep::Mouse(e) if e.kind == MouseKind::Moved && e.buttons == 1 => Some(e.at.x),
                _ => None,
            })
            .collect();
        assert_eq!(moves, [8.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        let up = &steps[steps.len() - 2];
        assert!(matches!(up, DragStep::Mouse(e) if e.kind == MouseKind::Released && e.at == TO));
    }

    #[test]
    fn an_html5_drag_drops_at_the_target() {
        let mut drag = Drag::new(FROM, TO);
        // Intercept, move, press, nudge.
        for _ in 0..4 {
            drag.next();
        }
        drag.intercepted();
        drag.intercepted();
        assert!(drag.is_html5());
        let steps = drain(&mut drag);
        assert_eq!(
            steps[..3],
            [
                DragStep::Drag(DragKind::Enter, TO),
                DragStep::Drag(DragKind::Over, TO),
                DragStep::Drag(DragKind::Drop, TO),
            ]
        );
        assert!(matches!(steps[3], DragStep::Mouse(e) if e.kind == MouseKind::Released));
        assert_eq!(steps[4], DragStep::Intercept(false));
        assert_eq!(steps.len(), 5);
    }

    #[test]
    fn a_short_drag_nudges_straight_to_the_target() {
        let near = Point { x: 3.0, y: 4.0 };
        assert_eq!(nudge(FROM, near), near);
        let far = Point { x: 0.0, y: 80.0 };
        assert_eq!(nudge(FROM, far), Point { x: 0.0, y: 8.0 });
    }

    #[test]
    fn drag_events_carry_the_intercepted_data() {
        let event = json!({ "data": { "items": [], "dragOperationsMask": 1 } });
        let data = intercepted_data("Input.dragIntercepted", &event).unwrap();
        assert_eq!(intercepted_data("Input.other", &event), None);
        assert_eq!(intercepted_data("Input.dragIntercepted", &json!({})), None);
        let params = drag_params(DragKind::Drop, TO, &data);
        assert_eq!(params["type"], "drop");
        assert_eq!(params["x"], 100.0);
        assert_eq!(params["data"]["dragOperationsMask"], 1);
    }

    #[test]
    fn drag_kinds_have_devtools_names() {
        let names: Vec<_> = [DragKind::Enter, DragKind::Over, DragKind::Drop]
            .iter()
            .map(|k| k.cdp_name())
            .collect();
        assert_eq!(names, ["dragEnter", "dragOver", "drop"]);
    }
}
