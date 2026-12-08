//! How far each space's tab list in the sidebar is scrolled.
//!
//! The list under the Essentials grid scrolls once its rows run past the foot.
//! Each space keeps its own offset, so switching spaces returns to where you
//! were. The geometry that applies an offset is `layout::SpaceLayout::scrolled`.

use std::collections::HashMap;

use tandem_core::TabId;

use crate::model::space::SpaceId;

/// Scroll offsets of the sidebar's tab lists, one per space.
#[derive(Debug, Default)]
pub struct SidebarScroll {
    offsets: HashMap<SpaceId, f64>,
    /// The tab last scrolled into view, so the list follows a newly active tab
    /// once, then leaves the scroll to you.
    shown: Option<TabId>,
}

impl SidebarScroll {
    /// How far `space`'s list is scrolled, in points from the top.
    #[must_use]
    pub fn of(&self, space: SpaceId) -> f64 {
        self.offsets.get(&space).copied().unwrap_or(0.0)
    }

    /// Scrolls `space`'s list by `dy`, a scroll event's delta: positive moves
    /// the list down, toward its top. `max` is the farthest it scrolls. True
    /// when it moved.
    pub fn scroll_by(&mut self, space: SpaceId, dy: f64, max: f64) -> bool {
        self.set(space, self.of(space) - dy, max)
    }

    /// Keeps `space`'s offset within `0..=max`, after rows closed or the
    /// sidebar grew. True when it moved.
    pub fn clamp(&mut self, space: SpaceId, max: f64) -> bool {
        self.set(space, self.of(space), max)
    }

    /// Scrolls `space`'s list just enough to show the row from `top` to
    /// `bottom`, in unscrolled page coordinates, in the visible band from
    /// `view_top` to `view_bottom`. True when it moved.
    pub fn reveal(
        &mut self,
        space: SpaceId,
        (top, bottom): (f64, f64),
        (view_top, view_bottom): (f64, f64),
        max: f64,
    ) -> bool {
        let scroll = self.of(space);
        let next = if top - scroll < view_top {
            top - view_top
        } else if bottom - scroll > view_bottom {
            bottom - view_bottom
        } else {
            return false;
        };
        self.set(space, next, max)
    }

    /// Notes the active tab. True when it changed since the last call, so the
    /// list should scroll it into view.
    pub fn note_active(&mut self, tab: Option<TabId>) -> bool {
        let changed = self.shown != tab;
        self.shown = tab;
        changed
    }

    /// Drops the offsets of spaces that no longer exist.
    pub fn retain(&mut self, keep: impl Fn(SpaceId) -> bool) {
        self.offsets.retain(|id, _| keep(*id));
    }

    fn set(&mut self, space: SpaceId, to: f64, max: f64) -> bool {
        let next = to.clamp(0.0, max.max(0.0));
        let moved = (next - self.of(space)).abs() > f64::EPSILON;
        if next == 0.0 {
            self.offsets.remove(&space);
        } else {
            self.offsets.insert(space, next);
        }
        moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: SpaceId = SpaceId(1);
    const B: SpaceId = SpaceId(2);

    #[test]
    fn starts_at_the_top() {
        let s = SidebarScroll::default();
        assert_eq!(s.of(A), 0.0);
    }

    #[test]
    fn scrolls_within_its_range() {
        let mut s = SidebarScroll::default();
        // Fingers moving up scroll the list down to later rows.
        assert!(s.scroll_by(A, -40.0, 100.0));
        assert_eq!(s.of(A), 40.0);
        assert!(s.scroll_by(A, -200.0, 100.0));
        assert_eq!(s.of(A), 100.0);
        assert!(!s.scroll_by(A, -10.0, 100.0));
        assert!(s.scroll_by(A, 500.0, 100.0));
        assert_eq!(s.of(A), 0.0);
        assert!(!s.scroll_by(A, 10.0, 100.0));
    }

    #[test]
    fn nothing_to_scroll_stays_put() {
        let mut s = SidebarScroll::default();
        assert!(!s.scroll_by(A, -40.0, 0.0));
        assert!(!s.scroll_by(A, -40.0, -20.0));
        assert_eq!(s.of(A), 0.0);
    }

    #[test]
    fn each_space_keeps_its_own_offset() {
        let mut s = SidebarScroll::default();
        s.scroll_by(A, -30.0, 100.0);
        assert_eq!(s.of(B), 0.0);
        s.retain(|id| id == B);
        assert_eq!(s.of(A), 0.0);
    }

    #[test]
    fn clamps_when_the_list_shrinks() {
        let mut s = SidebarScroll::default();
        s.scroll_by(A, -90.0, 100.0);
        assert!(s.clamp(A, 50.0));
        assert_eq!(s.of(A), 50.0);
        assert!(!s.clamp(A, 50.0));
    }

    #[test]
    fn reveals_a_row_above_or_below_the_view() {
        let mut s = SidebarScroll::default();
        // The view shows 100 to 300. A row at 400 to 430 is below it.
        assert!(s.reveal(A, (400.0, 430.0), (100.0, 300.0), 1000.0));
        assert_eq!(s.of(A), 130.0);
        // Already shown: no move.
        assert!(!s.reveal(A, (250.0, 280.0), (100.0, 300.0), 1000.0));
        // A row scrolled above the view comes back to its top edge.
        assert!(s.reveal(A, (150.0, 180.0), (100.0, 300.0), 1000.0));
        assert_eq!(s.of(A), 50.0);
    }

    #[test]
    fn follows_the_active_tab_once() {
        let mut s = SidebarScroll::default();
        let tab = TabId::new();
        assert!(s.note_active(Some(tab)));
        assert!(!s.note_active(Some(tab)));
        assert!(s.note_active(None));
    }
}
