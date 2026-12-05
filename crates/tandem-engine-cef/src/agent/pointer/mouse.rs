//! Mouse buttons, modifier keys and the `Input.dispatchMouseEvent` calls for a click
//! or a hover.
//!
//! A click is a move to the point, then one press and release per click, each with a
//! rising `clickCount`, so a double click fires `click`, `click` and `dblclick` as a
//! real one does.

use serde_json::{Value, json};
use tandem_core::action::{Modifier, MouseButton};

use super::geometry::Point;

/// The DevTools name for the `button` parameter.
pub(crate) fn button_name(button: MouseButton) -> &'static str {
    match button {
        MouseButton::Left => "left",
        MouseButton::Middle => "middle",
        MouseButton::Right => "right",
    }
}

/// The bit a button sets in the `buttons` parameter while it is held.
pub(crate) fn button_mask(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
    }
}

/// The DevTools `modifiers` bit field for a set of keys. Repeats count once.
pub(crate) fn modifier_mask(keys: &[Modifier]) -> u32 {
    keys.iter().fold(0, |mask, k| {
        mask | match k {
            Modifier::Alt => 1,
            Modifier::Control => 2,
            Modifier::Meta => 4,
            Modifier::Shift => 8,
        }
    })
}

/// Most clicks in one action. Three is a triple click, which selects a paragraph.
pub(crate) const MAX_CLICKS: u32 = 3;

/// What an `Input.dispatchMouseEvent` call does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MouseKind {
    /// The pointer moves.
    Moved,
    /// A button goes down.
    Pressed,
    /// A button comes up.
    Released,
    /// The wheel turns.
    Wheel,
}

impl MouseKind {
    /// The DevTools name for the `type` parameter.
    pub(crate) fn cdp_name(self) -> &'static str {
        match self {
            MouseKind::Moved => "mouseMoved",
            MouseKind::Pressed => "mousePressed",
            MouseKind::Released => "mouseReleased",
            MouseKind::Wheel => "mouseWheel",
        }
    }
}

/// One `Input.dispatchMouseEvent` call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MouseEvent {
    /// What happens.
    pub kind: MouseKind,
    /// Where, in CSS pixels of the viewport.
    pub at: Point,
    /// The button that changes, or `None` for a move or a wheel turn.
    pub button: Option<MouseButton>,
    /// Buttons held after this event, as a bit field.
    pub buttons: u32,
    /// Which click this is in a run of clicks, from 1. Zero for moves.
    pub click_count: u32,
    /// Modifier keys held, as a bit field.
    pub modifiers: u32,
    /// Wheel movement down, in CSS pixels. Zero unless this is a wheel turn.
    pub delta_y: f64,
}

impl MouseEvent {
    /// A move to `at` with `buttons` held. A held button is named too, since Chromium
    /// only treats a move as a drag when it says which button is down.
    pub(crate) fn moved(at: Point, buttons: u32, modifiers: u32) -> MouseEvent {
        let held = [MouseButton::Left, MouseButton::Right, MouseButton::Middle]
            .into_iter()
            .find(|b| buttons & button_mask(*b) != 0);
        MouseEvent {
            kind: MouseKind::Moved,
            at,
            button: held,
            buttons,
            click_count: 0,
            modifiers,
            delta_y: 0.0,
        }
    }

    /// A press of `button` at `at`, the `count`th in a run of clicks.
    pub(crate) fn pressed(
        at: Point,
        button: MouseButton,
        count: u32,
        modifiers: u32,
    ) -> MouseEvent {
        MouseEvent {
            kind: MouseKind::Pressed,
            at,
            button: Some(button),
            buttons: button_mask(button),
            click_count: count,
            modifiers,
            delta_y: 0.0,
        }
    }

    /// A release of `button` at `at`, the `count`th in a run of clicks.
    pub(crate) fn released(
        at: Point,
        button: MouseButton,
        count: u32,
        modifiers: u32,
    ) -> MouseEvent {
        MouseEvent {
            kind: MouseKind::Released,
            at,
            button: Some(button),
            buttons: 0,
            click_count: count,
            modifiers,
            delta_y: 0.0,
        }
    }

    /// A wheel turn of `delta_y` pixels at `at`.
    pub(crate) fn wheel(at: Point, delta_y: f64) -> MouseEvent {
        MouseEvent {
            kind: MouseKind::Wheel,
            at,
            button: None,
            buttons: 0,
            click_count: 0,
            modifiers: 0,
            delta_y,
        }
    }
}

impl MouseEvent {
    /// The `Input.dispatchMouseEvent` parameters.
    pub(crate) fn params(&self) -> Value {
        let mut params = json!({
            "type": self.kind.cdp_name(),
            "x": self.at.x,
            "y": self.at.y,
            "modifiers": self.modifiers,
            "buttons": self.buttons,
            "pointerType": "mouse",
        });
        if let Some(button) = self.button {
            params["button"] = json!(button_name(button));
            params["clickCount"] = json!(self.click_count);
        }
        if self.kind == MouseKind::Wheel {
            params["deltaX"] = json!(0);
            params["deltaY"] = json!(self.delta_y);
        }
        params
    }
}

/// The events for `count` clicks of `button` at `at`. `count` is held between 1 and
/// [`MAX_CLICKS`].
pub(crate) fn click(at: Point, button: MouseButton, count: u8, modifiers: u32) -> Vec<MouseEvent> {
    let count = u32::from(count).clamp(1, MAX_CLICKS);
    let mut events = vec![MouseEvent::moved(at, 0, modifiers)];
    for n in 1..=count {
        events.push(MouseEvent::pressed(at, button, n, modifiers));
        events.push(MouseEvent::released(at, button, n, modifiers));
    }
    events
}

/// The events for a hover at `at`: one move, which fires `mouseover`, `mouseenter`
/// and `:hover`.
pub(crate) fn hover(at: Point) -> Vec<MouseEvent> {
    vec![MouseEvent::moved(at, 0, 0)]
}

/// Whether `events` press a button, as a click does. A page shows a click's effect at
/// once, so its settle can be quick. A hover alone is not, since menus wait to open.
pub(crate) fn presses(events: &[MouseEvent]) -> bool {
    events.iter().any(|e| e.kind == MouseKind::Pressed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Point = Point { x: 10.0, y: 20.0 };

    #[test]
    fn a_click_presses_and_a_hover_does_not() {
        assert!(presses(&click(AT, MouseButton::Left, 1, 0)));
        assert!(!presses(&hover(AT)));
    }

    #[test]
    fn a_single_click_moves_presses_and_releases() {
        let events = click(AT, MouseButton::Left, 1, 0);
        let kinds: Vec<_> = events.iter().map(|e| e.kind.cdp_name()).collect();
        assert_eq!(kinds, ["mouseMoved", "mousePressed", "mouseReleased"]);
        assert_eq!(events[1].buttons, 1);
        assert_eq!(events[2].buttons, 0);
        assert!(events.iter().all(|e| e.at == AT));
    }

    #[test]
    fn a_double_click_counts_up() {
        let counts: Vec<_> = click(AT, MouseButton::Left, 2, 0)
            .iter()
            .map(|e| e.click_count)
            .collect();
        assert_eq!(counts, [0, 1, 1, 2, 2]);
    }

    #[test]
    fn click_count_is_held_in_range() {
        assert_eq!(click(AT, MouseButton::Left, 0, 0).len(), 3);
        assert_eq!(
            click(AT, MouseButton::Left, 9, 0).len(),
            1 + 2 * MAX_CLICKS as usize
        );
    }

    #[test]
    fn buttons_have_devtools_names_and_bits() {
        let right = click(AT, MouseButton::Right, 1, 0);
        assert_eq!(right[1].button.map(button_name), Some("right"));
        assert_eq!(right[1].buttons, 2);
        assert_eq!(button_mask(MouseButton::Middle), 4);
    }

    #[test]
    fn modifiers_make_one_bit_field() {
        assert_eq!(modifier_mask(&[]), 0);
        assert_eq!(modifier_mask(&[Modifier::Meta, Modifier::Shift]), 12);
        assert_eq!(modifier_mask(&[Modifier::Alt, Modifier::Alt]), 1);
        assert_eq!(modifier_mask(&[Modifier::Control]), 2);
        let events = click(AT, MouseButton::Left, 1, 4);
        assert!(events.iter().all(|e| e.modifiers == 4));
    }

    #[test]
    fn a_hover_is_one_move() {
        assert_eq!(hover(AT), [MouseEvent::moved(AT, 0, 0)]);
    }

    #[test]
    fn params_carry_only_what_the_event_needs() {
        let press = MouseEvent::pressed(AT, MouseButton::Left, 2, 8).params();
        assert_eq!(
            press,
            json!({ "type": "mousePressed", "x": 10.0, "y": 20.0, "modifiers": 8,
                    "buttons": 1, "pointerType": "mouse", "button": "left", "clickCount": 2 })
        );
        let moved = MouseEvent::moved(AT, 0, 0).params();
        assert_eq!(moved.get("button"), None);
        let held = MouseEvent::moved(AT, 1, 0).params();
        assert_eq!(held["button"], "left");
        assert_eq!(held["buttons"], 1);
        let wheel = MouseEvent::wheel(AT, -300.0).params();
        assert_eq!(wheel["type"], "mouseWheel");
        assert_eq!(wheel["deltaY"], -300.0);
    }
}
