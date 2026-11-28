//! What one view answers in `hitTest:`.
//!
//! AppKit asks each view, from the window down, which view under a point
//! should take the event. NSView's own answer is the deepest subview whose
//! frame holds the point, or the view itself, or nothing outside its frame.
//! Our views change that answer in a few set ways, one [`HitRule`] each.

/// How a view answers `hitTest:`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitRule {
    /// NSView's own answer.
    Plain,
    /// Only paints. Every point falls through to the views below, whatever
    /// the view's alpha. Pills, badges, toasts and bands over the page.
    Decoration,
    /// Takes every point NSView would give to it or a subview, so one handler
    /// sees clicks on its labels and rows too. The sidebar and the pill.
    Capture,
    /// Takes every point inside its bounds, and none outside. Covers that
    /// block the page under them, like a failed load's page.
    Block,
    /// Like [`HitRule::Block`], except points on one of its own targets, such
    /// as a text field, get NSView's answer so the field can take them.
    BlockAround,
    /// Takes points on one of its own drawn targets. Elsewhere inside, NSView's
    /// answer finds the controls it holds. Nothing outside.
    TargetsFirst,
}

/// What a view's `hitTest:` does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitStep {
    /// Returns nil: the point falls through to the views below.
    Pass,
    /// Returns the view itself.
    Take,
    /// Returns NSView's own answer.
    Default,
    /// Asks NSView. Returns the view itself if that found anything, else nil.
    TakeIfDefault,
}

impl HitRule {
    /// The step for a point. `inside` is true when the point lies in the
    /// view's bounds, and `on_target` when it lies on one of the view's own
    /// targets. Rules that do not need them ignore them.
    #[must_use]
    pub fn step(self, inside: bool, on_target: bool) -> HitStep {
        match self {
            Self::Plain => HitStep::Default,
            Self::Decoration => HitStep::Pass,
            Self::Capture => HitStep::TakeIfDefault,
            Self::Block if inside => HitStep::Take,
            Self::BlockAround if inside && on_target => HitStep::Default,
            Self::BlockAround if inside => HitStep::Take,
            Self::TargetsFirst if inside && on_target => HitStep::Take,
            Self::TargetsFirst if inside => HitStep::Default,
            Self::Block | Self::BlockAround | Self::TargetsFirst => HitStep::Pass,
        }
    }

    /// True when the view takes clicks anywhere in its frame, so nothing
    /// below it can get one there.
    #[must_use]
    pub fn catches(self) -> bool {
        self != Self::Decoration
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [HitRule; 6] = [
        HitRule::Plain,
        HitRule::Decoration,
        HitRule::Capture,
        HitRule::Block,
        HitRule::BlockAround,
        HitRule::TargetsFirst,
    ];

    #[test]
    fn a_decoration_never_takes_a_point() {
        for inside in [true, false] {
            for on_target in [true, false] {
                assert_eq!(HitRule::Decoration.step(inside, on_target), HitStep::Pass);
            }
        }
        assert!(!HitRule::Decoration.catches());
    }

    #[test]
    fn a_plain_view_asks_appkit() {
        assert_eq!(HitRule::Plain.step(true, false), HitStep::Default);
        assert_eq!(HitRule::Plain.step(false, false), HitStep::Default);
    }

    #[test]
    fn a_capture_view_takes_what_appkit_finds() {
        assert_eq!(HitRule::Capture.step(true, false), HitStep::TakeIfDefault);
        assert_eq!(HitRule::Capture.step(false, false), HitStep::TakeIfDefault);
    }

    #[test]
    fn a_block_takes_everything_inside_and_nothing_outside() {
        assert_eq!(HitRule::Block.step(true, false), HitStep::Take);
        assert_eq!(HitRule::Block.step(true, true), HitStep::Take);
        assert_eq!(HitRule::Block.step(false, false), HitStep::Pass);
    }

    #[test]
    fn a_dialog_lets_its_fields_take_their_clicks() {
        assert_eq!(HitRule::BlockAround.step(true, true), HitStep::Default);
        assert_eq!(HitRule::BlockAround.step(true, false), HitStep::Take);
        assert_eq!(HitRule::BlockAround.step(false, true), HitStep::Pass);
        assert_eq!(HitRule::BlockAround.step(false, false), HitStep::Pass);
    }

    #[test]
    fn a_stage_takes_its_targets_then_its_controls() {
        assert_eq!(HitRule::TargetsFirst.step(true, true), HitStep::Take);
        assert_eq!(HitRule::TargetsFirst.step(true, false), HitStep::Default);
        assert_eq!(HitRule::TargetsFirst.step(false, true), HitStep::Pass);
        assert_eq!(HitRule::TargetsFirst.step(false, false), HitStep::Pass);
    }

    #[test]
    fn only_decorations_let_clicks_through() {
        for rule in ALL {
            assert_eq!(rule.catches(), rule != HitRule::Decoration, "{rule:?}");
        }
    }
}
