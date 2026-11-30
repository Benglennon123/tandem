//! What a form control holds now: checked or not, its number, whether it takes typing.
//!
//! `fill_form` reads it to click a checkbox only when it has to change, and to step a
//! custom slider with arrow keys until it reaches the value.

use serde_json::{Value, json};

/// The page function that reads a control. `this` is the node.
pub(crate) const STATE: &str = r"function() {
  const el = this;
  const aria = (n) => el.getAttribute(n);
  const input = el instanceof HTMLInputElement;
  const typed = ['text', 'search', 'email', 'url', 'tel', 'password', 'number'];
  const editable = el.isContentEditable || el instanceof HTMLTextAreaElement
    || (input && typed.includes(el.type));
  const box = input && (el.type === 'checkbox' || el.type === 'radio');
  const checked = box ? el.checked : (aria('aria-checked') === 'true' || aria('aria-pressed') === 'true');
  const native = input && (el.type === 'range' || el.type === 'number');
  const now = native ? Number(el.value) : Number(aria('aria-valuenow'));
  const expanded = aria('aria-expanded') === 'true';
  return { native, editable, checked, expanded, now: aria('aria-valuenow') === null && !native ? null : now };
}";

/// The `Runtime.callFunctionOn` parameters that run [`STATE`] on a node.
pub(crate) fn state(object_id: &str) -> Value {
    json!({
        "objectId": object_id,
        "functionDeclaration": STATE,
        "returnByValue": true,
    })
}

/// A control, as [`STATE`] read it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct NodeState {
    /// A native range or number input, which takes its value as text.
    pub(crate) native: bool,
    /// Takes typing: a text input, textarea or `contenteditable`.
    pub(crate) editable: bool,
    /// Checked, or pressed for a toggle button.
    pub(crate) checked: bool,
    /// Its popup or submenu is open, by `aria-expanded`.
    pub(crate) expanded: bool,
    /// The number it holds, for sliders and spinbuttons.
    pub(crate) now: Option<f64>,
}

impl NodeState {
    /// Reads the `result.value` of the call.
    pub(crate) fn read(value: &Value) -> Self {
        let flag = |k: &str| value[k].as_bool().unwrap_or(false);
        Self {
            native: flag("native"),
            editable: flag("editable"),
            checked: flag("checked"),
            expanded: flag("expanded"),
            now: value["now"].as_f64().filter(|n| n.is_finite()),
        }
    }
}

/// The most arrow key presses one slider fill sends.
pub(crate) const SLIDER_MAX_STEPS: usize = 400;

/// The arrow key that moves a slider from `now` towards `target`, or `None` once it is
/// there.
pub(crate) fn slider_key(now: f64, target: f64) -> Option<&'static str> {
    if (now - target).abs() < 1e-9 {
        None
    } else if now < target {
        Some("ArrowRight")
    } else {
        Some("ArrowLeft")
    }
}

/// Whether a step from `before` to `after` passed `target`, or went nowhere. Either
/// way the slider is as close as its steps allow.
pub(crate) fn slider_done(before: f64, after: f64, target: f64) -> bool {
    (after - before).abs() < 1e-9 || (before - target).signum() != (after - target).signum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_reads_what_the_page_returned() {
        let s = NodeState::read(
            &json!({ "native": false, "editable": true, "checked": false, "now": null }),
        );
        assert_eq!(
            s,
            NodeState {
                editable: true,
                ..NodeState::default()
            }
        );
        let s = NodeState::read(&json!({ "checked": true, "expanded": true, "now": 18.5 }));
        assert!(s.checked && s.expanded);
        assert_eq!(s.now, Some(18.5));
        assert_eq!(NodeState::read(&Value::Null), NodeState::default());
        assert_eq!(state("o")["objectId"], "o");
    }

    #[test]
    fn a_slider_steps_towards_the_target_and_stops() {
        assert_eq!(slider_key(18.0, 21.5), Some("ArrowRight"));
        assert_eq!(slider_key(25.0, 21.5), Some("ArrowLeft"));
        assert_eq!(slider_key(21.5, 21.5), None);
        assert!(!slider_done(18.0, 18.5, 21.5));
        assert!(slider_done(21.0, 22.0, 21.5), "passed it");
        assert!(slider_done(30.0, 30.0, 35.0), "at the end");
        assert!(slider_done(21.0, 21.5, 21.5), "reached it");
    }
}
