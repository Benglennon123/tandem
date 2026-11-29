//! Mouse buttons, modifier keys and the `Input.dispatchMouseEvent` calls for a click
//! or a hover.
//!
//! A click is a move to the point, then one press and release per click, each with a
//! rising `clickCount`, so a double click fires `click`, `click` and `dblclick` as a
//! real one does.

use super::geometry::Point;

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Button {
    /// The primary button.
    #[default]
    Left,
    /// The wheel button.
    Middle,
    /// The secondary button, which opens context menus.
    Right,
}

impl Button {
    /// The DevTools name for the `button` parameter.
    pub(crate) fn cdp_name(self) -> &'static str {
        match self {
            Button::Left => "left",
            Button::Middle => "middle",
            Button::Right => "right",
        }
    }

    /// The bit this button sets in the `buttons` parameter while it is held.
    pub(crate) fn mask(self) -> u32 {
        match self {
            Button::Left => 1,
            Button::Right => 2,
            Button::Middle => 4,
        }
    }
}

/// A modifier key held during a click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Modifier {
    /// Option on a Mac keyboard.
    Alt,
    /// Control.
    Control,
    /// Command on a Mac keyboard.
    Meta,
    /// Shift.
    Shift,
}

impl Modifier {
    /// The bit this key sets in the DevTools `modifiers` parameter.
    pub(crate) fn mask(self) -> u32 {
        match self {
            Modifier::Alt => 1,
            Modifier::Control => 2,
            Modifier::Meta => 4,
            Modifier::Shift => 8,
        }
    }
}

/// The DevTools `modifiers` bit field for a set of keys. Repeats count once.
pub(crate) fn modifier_mask(keys: &[Modifier]) -> u32 {
    keys.iter().fold(0, |mask, k| mask | k.mask())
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
    pub button: Option<Button>,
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
    /// A move to `at` with `buttons` held.
    pub(crate) fn moved(at: Point, buttons: u32, modifiers: u32) -> MouseEvent {
        MouseEvent {
            kind: MouseKind::Moved,
            at,
            button: None,
            buttons,
            click_count: 0,
            modifiers,
            delta_y: 0.0,
        }
    }

    /// A press of `button` at `at`, the `count`th in a run of clicks.
    pub(crate) fn pressed(at: Point, button: Button, count: u32, modifiers: u32) -> MouseEvent {
        MouseEvent {
            kind: MouseKind::Pressed,
            at,
            button: Some(button),
            buttons: button.mask(),
            click_count: count,
            modifiers,
            delta_y: 0.0,
        }
    }

    /// A release of `button` at `at`, the `count`th in a run of clicks.
    pub(crate) fn released(at: Point, button: Button, count: u32, modifiers: u32) -> MouseEvent {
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

/// The events for `count` clicks of `button` at `at`. `count` is held between 1 and
/// [`MAX_CLICKS`].
pub(crate) fn click(at: Point, button: Button, count: u32, modifiers: u32) -> Vec<MouseEvent> {
    let count = count.clamp(1, MAX_CLICKS);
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

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Point = Point { x: 10.0, y: 20.0 };

    #[test]
    fn a_single_click_moves_presses_and_releases() {
        let events = click(AT, Button::Left, 1, 0);
        let kinds: Vec<_> = events.iter().map(|e| e.kind.cdp_name()).collect();
        assert_eq!(kinds, ["mouseMoved", "mousePressed", "mouseReleased"]);
        assert_eq!(events[1].buttons, 1);
        assert_eq!(events[2].buttons, 0);
        assert!(events.iter().all(|e| e.at == AT));
    }

    #[test]
    fn a_double_click_counts_up() {
        let counts: Vec<_> = click(AT, Button::Left, 2, 0)
            .iter()
            .map(|e| e.click_count)
            .collect();
        assert_eq!(counts, [0, 1, 1, 2, 2]);
    }

    #[test]
    fn click_count_is_held_in_range() {
        assert_eq!(click(AT, Button::Left, 0, 0).len(), 3);
        assert_eq!(
            click(AT, Button::Left, 9, 0).len(),
            1 + 2 * MAX_CLICKS as usize
        );
    }

    #[test]
    fn buttons_have_devtools_names_and_bits() {
        let right = click(AT, Button::Right, 1, 0);
        assert_eq!(right[1].button.map(Button::cdp_name), Some("right"));
        assert_eq!(right[1].buttons, 2);
        assert_eq!(Button::Middle.mask(), 4);
        assert_eq!(Button::default(), Button::Left);
    }

    #[test]
    fn modifiers_make_one_bit_field() {
        assert_eq!(modifier_mask(&[]), 0);
        assert_eq!(modifier_mask(&[Modifier::Meta, Modifier::Shift]), 12);
        assert_eq!(modifier_mask(&[Modifier::Alt, Modifier::Alt]), 1);
        assert_eq!(modifier_mask(&[Modifier::Control]), 2);
        let events = click(AT, Button::Left, 1, 4);
        assert!(events.iter().all(|e| e.modifiers == 4));
    }

    #[test]
    fn a_hover_is_one_move() {
        assert_eq!(hover(AT), [MouseEvent::moved(AT, 0, 0)]);
    }
}
