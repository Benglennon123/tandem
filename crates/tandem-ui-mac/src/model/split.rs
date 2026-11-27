//! Split view: two tabs of a space side by side in the page sheet.
//!
//! A [`SplitPair`] joins two tabs of one space, left and right, with the share
//! of the sheet the left pane takes. The space's active tab is the focused
//! pane, so focus needs no state of its own: clicking a pane activates its tab.
//! Showing a tab outside the pair hides the split but keeps it, so going back
//! to either tab shows both again. Closing, unloading or moving either tab away
//! un-splits, and its mate fills the sheet.
//!
//! [`SplitLayout`] turns a sheet size and a ratio into the two pane frames and
//! the 1 px rule between them. The AppKit layer puts the frames straight onto
//! the page views. The [`Browser`](super::Browser) methods live in
//! `browser::split`.

use tandem_core::TabId;

use super::layout::Rect;
use super::space::Space;
use crate::tokens::HAIRLINE;

pub use super::split_menu::SplitCommand;
pub(super) use super::split_menu::shortcuts;

/// Width of the rule between the panes. One hairline.
pub const SPLIT_DIVIDER: f64 = HAIRLINE;
/// Share of the sheet the left pane takes in a new split.
pub const DEFAULT_SPLIT_RATIO: f64 = 0.5;
/// Smallest share either pane may take.
pub const MIN_SPLIT_RATIO: f64 = 0.2;
/// Largest share the left pane may take. Leaves the right one its minimum.
pub const MAX_SPLIT_RATIO: f64 = 1.0 - MIN_SPLIT_RATIO;

/// Steps the ratio is stored in, so a pair compares exactly.
const RATIO_STEPS: f64 = 1000.0;

/// One side of a split.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SplitPane {
    /// The left pane.
    Left,
    /// The right pane.
    Right,
}

impl SplitPane {
    /// The pane across the rule.
    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

/// Two tabs of one space shown side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SplitPair {
    left: TabId,
    right: TabId,
    /// The left pane's share of the sheet, in thousandths.
    ratio: u16,
}

impl SplitPair {
    /// Pairs two tabs at the default ratio.
    #[must_use]
    pub fn new(left: TabId, right: TabId) -> Self {
        let mut pair = Self {
            left,
            right,
            ratio: 0,
        };
        pair.set_ratio(DEFAULT_SPLIT_RATIO);
        pair
    }

    /// The tab in the left pane.
    #[must_use]
    pub fn left(&self) -> TabId {
        self.left
    }

    /// The tab in the right pane.
    #[must_use]
    pub fn right(&self) -> TabId {
        self.right
    }

    /// The tab in `pane`.
    #[must_use]
    pub fn tab(&self, pane: SplitPane) -> TabId {
        match pane {
            SplitPane::Left => self.left,
            SplitPane::Right => self.right,
        }
    }

    /// Both tabs, left first.
    #[must_use]
    pub fn tabs(&self) -> [TabId; 2] {
        [self.left, self.right]
    }

    /// True when `tab` is one of the pair.
    #[must_use]
    pub fn contains(&self, tab: TabId) -> bool {
        self.left == tab || self.right == tab
    }

    /// The pane `tab` shows in, if it is one of the pair.
    #[must_use]
    pub fn pane_of(&self, tab: TabId) -> Option<SplitPane> {
        if tab == self.left {
            Some(SplitPane::Left)
        } else if tab == self.right {
            Some(SplitPane::Right)
        } else {
            None
        }
    }

    /// The tab beside `tab`, if `tab` is one of the pair.
    #[must_use]
    pub fn other(&self, tab: TabId) -> Option<TabId> {
        self.pane_of(tab).map(|p| self.tab(p.other()))
    }

    /// The left pane's share of the sheet, from [`MIN_SPLIT_RATIO`] to [`MAX_SPLIT_RATIO`].
    #[must_use]
    pub fn ratio(&self) -> f64 {
        f64::from(self.ratio) / RATIO_STEPS
    }

    /// Sets the left pane's share, held between the limits. Not a number keeps the default.
    pub fn set_ratio(&mut self, ratio: f64) {
        let ratio = clamp_ratio(ratio);
        // Clamped to 0.2..=0.8, so the steps fit a u16.
        self.ratio = (ratio * RATIO_STEPS).round() as u16;
    }

    /// The pair with its panes traded. The left pane keeps its width.
    #[must_use]
    pub fn swapped(self) -> Self {
        Self {
            left: self.right,
            right: self.left,
            ratio: self.ratio,
        }
    }
}

/// Holds a ratio between the limits. Not a number gives the default.
#[must_use]
pub fn clamp_ratio(ratio: f64) -> f64 {
    if ratio.is_nan() {
        return DEFAULT_SPLIT_RATIO;
    }
    ratio.clamp(MIN_SPLIT_RATIO, MAX_SPLIT_RATIO)
}

/// Where the panes and the rule sit inside the page sheet. Top-left origin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitLayout {
    /// The left pane.
    pub left: Rect,
    /// The 1 px rule between the panes.
    pub divider: Rect,
    /// The right pane.
    pub right: Rect,
}

impl SplitLayout {
    /// Lays out a `width` by `height` sheet with the left pane taking `ratio`
    /// of the room beside the rule. Edges land on whole points.
    #[must_use]
    pub fn new(width: f64, height: f64, ratio: f64) -> Self {
        let width = width.max(0.0);
        let height = height.max(0.0);
        let room = (width - SPLIT_DIVIDER).max(0.0);
        let left_w = (room * clamp_ratio(ratio)).round();
        let rule_x = left_w;
        let right_x = (rule_x + SPLIT_DIVIDER).min(width);
        Self {
            left: Rect::new(0.0, 0.0, left_w, height),
            divider: Rect::new(rule_x, 0.0, right_x - rule_x, height),
            right: Rect::new(right_x, 0.0, (width - right_x).max(0.0), height),
        }
    }

    /// The frame of `pane`.
    #[must_use]
    pub fn frame(&self, pane: SplitPane) -> Rect {
        match pane {
            SplitPane::Left => self.left,
            SplitPane::Right => self.right,
        }
    }

    /// The pane under `x`, in sheet points. The rule belongs to the left pane.
    #[must_use]
    pub fn pane_at(&self, x: f64) -> SplitPane {
        if x < self.right.x {
            SplitPane::Left
        } else {
            SplitPane::Right
        }
    }
}

/// The ratio that puts the rule under `x` on a sheet `width` wide, held between
/// the limits. For dragging the rule.
#[must_use]
pub fn ratio_at(x: f64, width: f64) -> f64 {
    let room = width - SPLIT_DIVIDER;
    if room <= 0.0 {
        return DEFAULT_SPLIT_RATIO;
    }
    clamp_ratio(x / room)
}

impl Space {
    /// The split holding `tab` in this space, if any.
    #[must_use]
    pub fn split_of(&self, tab: TabId) -> Option<SplitPair> {
        self.splits.iter().copied().find(|s| s.contains(tab))
    }

    /// Every split in this space.
    #[must_use]
    pub fn splits(&self) -> &[SplitPair] {
        &self.splits
    }

    /// Ends the split holding `tab`. True if there was one.
    pub(super) fn unsplit(&mut self, tab: TabId) -> bool {
        let before = self.splits.len();
        self.splits.retain(|s| !s.contains(tab));
        self.splits.len() != before
    }

    /// Adds a split, ending any other split either tab was in.
    pub(super) fn add_split(&mut self, pair: SplitPair) {
        self.splits
            .retain(|s| !s.contains(pair.left) && !s.contains(pair.right));
        self.splits.push(pair);
    }

    /// Replaces the split holding `tab` with `pair`. False if there is none.
    pub(super) fn replace_split(&mut self, tab: TabId, pair: SplitPair) -> bool {
        match self.splits.iter_mut().find(|s| s.contains(tab)) {
            Some(slot) => {
                *slot = pair;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::keys::{Command, Modifiers};

    fn pair() -> (SplitPair, TabId, TabId) {
        let (a, b) = (TabId::new(), TabId::new());
        (SplitPair::new(a, b), a, b)
    }

    #[test]
    fn a_pair_knows_its_sides() {
        let (p, a, b) = pair();
        assert_eq!(p.tabs(), [a, b]);
        assert_eq!(p.pane_of(a), Some(SplitPane::Left));
        assert_eq!(p.pane_of(b), Some(SplitPane::Right));
        assert_eq!(p.other(a), Some(b));
        assert_eq!(p.other(b), Some(a));
        let stranger = TabId::new();
        assert!(!p.contains(stranger));
        assert_eq!(p.other(stranger), None);
        assert_eq!(p.tab(SplitPane::Right.other()), a);
    }

    #[test]
    fn ratio_starts_even_and_stays_in_bounds() {
        let (mut p, ..) = pair();
        assert!((p.ratio() - DEFAULT_SPLIT_RATIO).abs() < 1e-9);
        p.set_ratio(0.05);
        assert!((p.ratio() - MIN_SPLIT_RATIO).abs() < 1e-9);
        p.set_ratio(0.99);
        assert!((p.ratio() - MAX_SPLIT_RATIO).abs() < 1e-9);
        p.set_ratio(f64::NAN);
        assert!((p.ratio() - DEFAULT_SPLIT_RATIO).abs() < 1e-9);
        p.set_ratio(0.333);
        assert!((p.ratio() - 0.333).abs() < 1e-9);
    }

    #[test]
    fn swapping_trades_tabs_and_keeps_the_width() {
        let (mut p, a, b) = pair();
        p.set_ratio(0.3);
        let s = p.swapped();
        assert_eq!(s.tabs(), [b, a]);
        assert_eq!(s.ratio(), p.ratio());
        assert_eq!(s.swapped(), p);
    }

    #[test]
    fn layout_fills_the_sheet_with_a_hairline_between() {
        let l = SplitLayout::new(1001.0, 600.0, 0.5);
        assert_eq!(l.left, Rect::new(0.0, 0.0, 500.0, 600.0));
        assert_eq!(l.divider, Rect::new(500.0, 0.0, SPLIT_DIVIDER, 600.0));
        assert_eq!(l.right, Rect::new(501.0, 0.0, 500.0, 600.0));
        assert_eq!(l.left.width + l.divider.width + l.right.width, 1001.0);
    }

    #[test]
    fn layout_follows_the_ratio_on_whole_points() {
        let l = SplitLayout::new(901.0, 400.0, 0.25);
        assert_eq!(l.left.width, 225.0);
        assert_eq!(l.right.x, 226.0);
        assert_eq!(l.right.max_x(), 901.0);
        // An odd room rounds, and the panes still meet the rule exactly.
        let l = SplitLayout::new(800.0, 400.0, 0.5);
        assert_eq!(l.left.max_x(), l.divider.x);
        assert_eq!(l.divider.max_x(), l.right.x);
        assert_eq!(l.right.max_x(), 800.0);
    }

    #[test]
    fn layout_clamps_the_ratio_and_survives_a_tiny_sheet() {
        let wide = SplitLayout::new(1001.0, 10.0, 0.95);
        assert_eq!(wide.left.width, 800.0);
        let empty = SplitLayout::new(0.0, -5.0, 0.5);
        assert_eq!(empty.left.width, 0.0);
        assert_eq!(empty.right.width, 0.0);
        assert_eq!(empty.divider.width, 0.0);
        assert_eq!(empty.left.height, 0.0);
    }

    #[test]
    fn panes_are_hit_on_either_side_of_the_rule() {
        let l = SplitLayout::new(1001.0, 600.0, 0.5);
        assert_eq!(l.pane_at(10.0), SplitPane::Left);
        assert_eq!(l.pane_at(500.5), SplitPane::Left);
        assert_eq!(l.pane_at(501.0), SplitPane::Right);
        assert_eq!(l.pane_at(2000.0), SplitPane::Right);
        assert_eq!(l.frame(SplitPane::Right), l.right);
    }

    #[test]
    fn dragging_the_rule_maps_back_to_a_ratio() {
        assert!((ratio_at(250.0, 1001.0) - 0.25).abs() < 1e-9);
        assert!((ratio_at(0.0, 1001.0) - MIN_SPLIT_RATIO).abs() < 1e-9);
        assert!((ratio_at(1000.0, 1001.0) - MAX_SPLIT_RATIO).abs() < 1e-9);
        assert_eq!(ratio_at(10.0, 0.5), DEFAULT_SPLIT_RATIO);
        let l = SplitLayout::new(1001.0, 1.0, ratio_at(300.0, 1001.0));
        assert_eq!(l.divider.x, 300.0);
    }

    #[test]
    fn split_commands_round_trip_and_have_keys() {
        use super::super::keys::lookup;
        for c in [
            SplitCommand::Toggle,
            SplitCommand::Swap,
            SplitCommand::FocusOther,
        ] {
            let command = Command::Split(c);
            assert_eq!(Command::from_tag(command.tag()), Some(command));
        }
        assert_eq!(SplitCommand::from_tag(32), None);
        assert_eq!(
            lookup("s", Modifiers::CMD_OPTION),
            Some(Command::Split(SplitCommand::Toggle))
        );
        assert_eq!(
            lookup("\\", Modifiers::CMD_OPTION),
            Some(Command::Split(SplitCommand::FocusOther))
        );
    }
}
