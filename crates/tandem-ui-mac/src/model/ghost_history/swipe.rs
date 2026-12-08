//! A two-finger history swipe, as tandem's CEF patch 0008 reports it, and
//! where the picture of the page it goes to sits under the finger.
//!
//! The swipe draws the entry's picture in from the edge it comes from: back
//! from the left, forward from the right. It follows the finger until the swipe
//! would go, then the step covers the page with the whole picture.

/// Where a swipe is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// A horizontal swipe past the page's edge started.
    Began,
    /// The fingers moved.
    Progress,
    /// The swipe went far enough and ended: step now.
    Navigate,
    /// The swipe ended, after `Navigate` or without it.
    Ended,
}

impl Phase {
    /// Reads the patch's `phase` word.
    #[must_use]
    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "began" => Self::Began,
            "progress" => Self::Progress,
            "navigate" => Self::Navigate,
            "ended" => Self::Ended,
            _ => return None,
        })
    }
}

/// One report of a swipe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swipe {
    /// Where the swipe is.
    pub phase: Phase,
    /// It goes forward, not back.
    pub forward: bool,
    /// How far, from 0 to 1, 1 once it would go.
    pub progress: f64,
}

/// The share of the page the picture covers once the swipe would go.
pub const SHOWN_AT_GO: f64 = 0.33;

/// The picture's left edge, as a share of the page's width, for a swipe at
/// `progress`. Back comes in from the left, forward from the right.
#[must_use]
pub fn picture_left(progress: f64, forward: bool) -> f64 {
    let shown = SHOWN_AT_GO * progress.clamp(0.0, 1.0);
    if forward { 1.0 - shown } else { shown - 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phases_read_from_the_patch() {
        assert_eq!(Phase::parse("began"), Some(Phase::Began));
        assert_eq!(Phase::parse("navigate"), Some(Phase::Navigate));
        assert_eq!(Phase::parse("ended"), Some(Phase::Ended));
        assert_eq!(Phase::parse("Began"), None);
    }

    #[test]
    fn the_picture_follows_the_finger_from_its_edge() {
        assert!((picture_left(0.0, false) + 1.0).abs() < 1e-9);
        assert!((picture_left(1.0, false) - (SHOWN_AT_GO - 1.0)).abs() < 1e-9);
        assert!((picture_left(0.0, true) - 1.0).abs() < 1e-9);
        assert!((picture_left(1.0, true) - (1.0 - SHOWN_AT_GO)).abs() < 1e-9);
        assert_eq!(picture_left(4.0, false), picture_left(1.0, false));
        assert_eq!(picture_left(-1.0, true), picture_left(0.0, true));
    }
}
