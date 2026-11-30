//! The agent panel's controls: which one the pointer is on, and how a press
//! becomes a click.
//!
//! A control clicks when the button goes up over the same control it went down on,
//! as a native button does. Moving off it while held cancels the press.

use crate::model::layout::Rect;

/// One control in the agent panel or the replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// Folds the panel to a rail, or opens it again.
    Fold,
    /// Plays the agent's steps as a video.
    Replay,
    /// "Take over" or "Hand back".
    Action,
    /// Closes the replay.
    Close,
    /// Plays or pauses the replay.
    Play,
}

/// Where a control sits across its row, from the row's left edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    /// Its left edge.
    pub x: f64,
    /// Its width.
    pub width: f64,
}

impl Span {
    /// True when `x` is inside.
    #[must_use]
    pub fn contains(&self, x: f64) -> bool {
        x >= self.x && x < self.x + self.width
    }

    /// Its right edge.
    #[must_use]
    pub fn end(&self) -> f64 {
        self.x + self.width
    }
}

/// The control at `x`, `y`, if any. A press between two controls goes to neither.
#[must_use]
pub fn hit(spots: &[(Part, Rect)], x: f64, y: f64) -> Option<Part> {
    spots
        .iter()
        .find(|(_, r)| r.contains(x, y))
        .map(|&(part, _)| part)
}

/// What the pointer is doing to the controls of one surface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Press {
    /// The control under the pointer.
    hovered: Option<Part>,
    /// The control the button went down on, while it is held.
    down: Option<Part>,
}

impl Press {
    /// The control under the pointer.
    #[must_use]
    pub fn hovered(&self) -> Option<Part> {
        self.hovered
    }

    /// True while `part` shows pressed: held, with the pointer still on it.
    #[must_use]
    pub fn is_pressed(&self, part: Part) -> bool {
        self.down == Some(part) && self.hovered == Some(part)
    }

    /// The pointer moved onto `over`, with or without the button held. Returns true
    /// when how a control looks changed.
    pub fn moved(&mut self, over: Option<Part>) -> bool {
        let before = self.hovered;
        self.hovered = over;
        before != over
    }

    /// The pointer left the surface.
    pub fn left(&mut self) -> bool {
        let changed = self.hovered.is_some();
        self.hovered = None;
        changed
    }

    /// The button went down over `over`.
    pub fn down(&mut self, over: Option<Part>) {
        self.hovered = over;
        self.down = over;
    }

    /// The button went up over `over`. Returns the control that was clicked: the one
    /// it went down on, if it came up there too.
    pub fn up(&mut self, over: Option<Part>) -> Option<Part> {
        let clicked = self.down.filter(|&d| Some(d) == over);
        self.down = None;
        self.hovered = over;
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_finds_its_control_and_misses_the_gaps() {
        let spots = [
            (Part::Fold, Rect::new(10.0, 10.0, 28.0, 28.0)),
            (Part::Action, Rect::new(10.0, 50.0, 200.0, 36.0)),
        ];
        assert_eq!(hit(&spots, 20.0, 20.0), Some(Part::Fold));
        assert_eq!(hit(&spots, 20.0, 44.0), None);
        assert_eq!(hit(&spots, 209.0, 85.0), Some(Part::Action));
        assert_eq!(hit(&spots, 210.0, 60.0), None);
        assert_eq!(hit(&[], 0.0, 0.0), None);
    }

    #[test]
    fn a_click_needs_down_and_up_on_the_same_control() {
        let mut press = Press::default();
        press.down(Some(Part::Fold));
        assert!(press.is_pressed(Part::Fold));
        assert_eq!(press.up(Some(Part::Fold)), Some(Part::Fold));
        assert!(!press.is_pressed(Part::Fold));

        press.down(Some(Part::Fold));
        assert_eq!(press.up(Some(Part::Action)), None);

        press.down(None);
        assert_eq!(press.up(Some(Part::Action)), None);
    }

    #[test]
    fn dragging_off_a_control_lifts_its_press_and_back_on_restores_it() {
        let mut press = Press::default();
        press.down(Some(Part::Replay));
        assert!(press.moved(None));
        assert!(!press.is_pressed(Part::Replay));
        assert!(press.moved(Some(Part::Replay)));
        assert!(press.is_pressed(Part::Replay));
        assert!(!press.moved(Some(Part::Replay)));
    }

    #[test]
    fn leaving_clears_the_hover() {
        let mut press = Press::default();
        assert!(press.moved(Some(Part::Action)));
        assert_eq!(press.hovered(), Some(Part::Action));
        assert!(press.left());
        assert!(!press.left());
        assert_eq!(press.hovered(), None);
    }
}
