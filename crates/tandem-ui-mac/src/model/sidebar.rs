//! Sidebar state: expanded, compact, the hover peek in compact mode, and the
//! window edge it sits on. On `Top` the sidebar is the tab strip across the
//! top of the window, and it peeks down from the top edge.

pub use tandem_settings::SidebarSide;

use crate::model::layout::STRIP_HEIGHT;

/// How the sidebar sits in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarMode {
    /// Always visible. Content sits beside it.
    #[default]
    Expanded,
    /// Hidden. Content goes edge to edge. The sidebar peeks over content from the left edge.
    Compact,
}

/// Pointer distance from the window's left edge that starts a peek, in points.
pub const PEEK_EDGE: f64 = 6.0;
/// How near the sidebar's edge the pointer may leave the window and still
/// start a peek, in points. A quick flick to the edge often skips the
/// [`PEEK_EDGE`] strip between two moves, so leaving through that edge counts
/// too, as in Zen's compact mode.
pub const PEEK_EXIT_EDGE: f64 = 10.0;
/// How far past the sidebar's right edge the pointer may go before the peek ends, in points.
pub const PEEK_RELEASE: f64 = 24.0;
/// Narrowest sidebar.
pub const MIN_WIDTH: f64 = 180.0;
/// Widest sidebar.
pub const MAX_WIDTH: f64 = 420.0;
/// Width on first launch.
pub const DEFAULT_WIDTH: f64 = 240.0;

/// Sidebar state.
#[derive(Debug, Clone, PartialEq)]
pub struct Sidebar {
    mode: SidebarMode,
    peeking: bool,
    width: f64,
    /// From the appearance settings, not the saved session.
    side: SidebarSide,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            mode: SidebarMode::Expanded,
            peeking: false,
            width: DEFAULT_WIDTH,
            side: SidebarSide::Left,
        }
    }
}

impl Sidebar {
    /// The sidebar on a fresh profile: closed, so the first page gets the whole
    /// window. It peeks from the left edge, and the toggle opens it for good.
    #[must_use]
    pub fn first_run() -> Self {
        Self {
            mode: SidebarMode::Compact,
            ..Self::default()
        }
    }

    /// Current mode.
    #[must_use]
    pub fn mode(&self) -> SidebarMode {
        self.mode
    }

    /// True in compact mode.
    #[must_use]
    pub fn is_compact(&self) -> bool {
        self.mode == SidebarMode::Compact
    }

    /// True while the sidebar peeks over content in compact mode.
    #[must_use]
    pub fn is_peeking(&self) -> bool {
        self.peeking
    }

    /// True when the human can see the sidebar.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        !self.is_compact() || self.peeking
    }

    /// Sidebar width in points.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.width
    }

    /// The window edge it sits on.
    #[must_use]
    pub fn side(&self) -> SidebarSide {
        self.side
    }

    /// Moves it to the other edge of the window. Returns true if it moved.
    pub fn set_side(&mut self, side: SidebarSide) -> bool {
        let moved = side != self.side;
        self.side = side;
        moved
    }

    /// The pointer's distance from the edge the sidebar sits on, from its `x`
    /// and `y` in a window `width` wide, measured from the top left. Feed this
    /// to [`Sidebar::pointer_moved`].
    #[must_use]
    pub fn edge_distance(&self, x: f64, y: f64, width: f64) -> f64 {
        match self.side {
            SidebarSide::Left => x,
            SidebarSide::Right => width - x,
            SidebarSide::Top => y,
        }
    }

    /// How far the sidebar reaches in from its edge: its width on a side, the
    /// strip's height on top.
    #[must_use]
    pub fn depth(&self) -> f64 {
        if self.side.is_top() {
            STRIP_HEIGHT
        } else {
            self.width
        }
    }

    /// Sets the width, clamped to the allowed range.
    pub fn set_width(&mut self, width: f64) {
        self.width = width.clamp(MIN_WIDTH, MAX_WIDTH);
    }

    /// Switches between expanded and compact. Ends any peek.
    pub fn toggle_compact(&mut self) {
        self.mode = match self.mode {
            SidebarMode::Expanded => SidebarMode::Compact,
            SidebarMode::Compact => SidebarMode::Expanded,
        };
        self.peeking = false;
    }

    /// Feeds the pointer's distance from the sidebar's edge of the window, from
    /// [`Sidebar::edge_distance`]. Returns true if the peek changed.
    pub fn pointer_moved(&mut self, x: f64) -> bool {
        if !self.is_compact() {
            return false;
        }
        let peek = if self.peeking {
            x <= self.depth() + PEEK_RELEASE
        } else {
            x <= PEEK_EDGE
        };
        self.set_peeking(peek)
    }

    /// The pointer left the window, at a distance from the sidebar's edge.
    /// Leaving through that edge, or within [`PEEK_EXIT_EDGE`] of it, starts or
    /// keeps the peek. Leaving anywhere else ends it.
    pub fn pointer_left_window(&mut self, x: f64) -> bool {
        self.set_peeking(x <= PEEK_EXIT_EDGE)
    }

    /// Shows or hides the peek directly. Ignored outside compact mode. Returns true if it changed.
    pub fn set_peeking(&mut self, peeking: bool) -> bool {
        let peeking = peeking && self.is_compact();
        let changed = peeking != self.peeking;
        self.peeking = peeking;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_peek_follows_the_side() {
        let mut s = Sidebar::first_run();
        assert_eq!(s.side(), SidebarSide::Left);
        assert!(s.set_side(SidebarSide::Right));
        assert!(!s.set_side(SidebarSide::Right));
        // Near the right edge of a 1000 point window.
        assert!(s.pointer_moved(s.edge_distance(997.0, 300.0, 1000.0)));
        assert!(s.is_peeking());
        // Leaving past the right edge keeps it.
        assert!(!s.pointer_left_window(s.edge_distance(1001.0, 300.0, 1000.0)));
        assert!(s.pointer_left_window(s.edge_distance(500.0, 300.0, 1000.0)));
        assert!(!s.is_peeking());
    }

    #[test]
    fn the_strip_peeks_from_the_top_and_hides_below_it() {
        let mut s = Sidebar::first_run();
        s.set_side(SidebarSide::Top);
        // The left edge does nothing on top.
        assert!(!s.pointer_moved(s.edge_distance(0.0, 300.0, 1000.0)));
        assert!(s.pointer_moved(s.edge_distance(500.0, 2.0, 1000.0)));
        assert!(s.is_peeking());
        // Moving along the strip keeps it, whatever the sidebar's width.
        assert!(!s.pointer_moved(s.edge_distance(900.0, STRIP_HEIGHT, 1000.0)));
        assert!((s.depth() - STRIP_HEIGHT).abs() < f64::EPSILON);
        // Leaving through the top keeps it. Moving down into the page hides it.
        assert!(!s.pointer_left_window(s.edge_distance(500.0, -2.0, 1000.0)));
        let below = STRIP_HEIGHT + PEEK_RELEASE + 1.0;
        assert!(s.pointer_moved(s.edge_distance(500.0, below, 1000.0)));
        assert!(!s.is_peeking());
    }

    #[test]
    fn a_fresh_profile_starts_closed() {
        let mut s = Sidebar::first_run();
        assert!(s.is_compact());
        assert!(!s.is_visible());
        assert!((s.width() - DEFAULT_WIDTH).abs() < f64::EPSILON);
        assert!(s.pointer_moved(0.0));
        s.toggle_compact();
        assert_eq!(s.mode(), SidebarMode::Expanded);
    }

    #[test]
    fn expanded_never_peeks() {
        let mut s = Sidebar::default();
        assert!(!s.pointer_moved(0.0));
        assert!(!s.set_peeking(true));
        assert!(s.is_visible());
    }

    #[test]
    fn compact_peeks_at_the_edge_and_releases_past_the_sidebar() {
        let mut s = Sidebar::default();
        s.toggle_compact();
        assert!(!s.is_visible());
        assert!(!s.pointer_moved(100.0));
        assert!(s.pointer_moved(2.0));
        assert!(s.is_peeking());
        // Moving across the sidebar keeps it open.
        assert!(!s.pointer_moved(DEFAULT_WIDTH));
        assert!(s.pointer_moved(DEFAULT_WIDTH + PEEK_RELEASE + 1.0));
        assert!(!s.is_peeking());
    }

    #[test]
    fn leaving_to_the_left_keeps_the_peek() {
        let mut s = Sidebar::default();
        s.toggle_compact();
        s.pointer_moved(0.0);
        assert!(!s.pointer_left_window(-3.0));
        assert!(s.is_peeking());
        assert!(s.pointer_left_window(500.0));
        assert!(!s.is_peeking());
    }

    #[test]
    fn a_flick_out_through_the_edge_starts_the_peek() {
        // The last move landed short of the edge strip, then the pointer left.
        for side in [SidebarSide::Left, SidebarSide::Right, SidebarSide::Top] {
            let mut s = Sidebar::first_run();
            s.set_side(side);
            assert!(!s.pointer_moved(40.0));
            assert!(s.pointer_left_window(-12.0), "{side:?}");
            assert!(s.is_peeking());
        }
        // Just inside the edge counts too, a little further in does not.
        let mut s = Sidebar::first_run();
        assert!(s.pointer_left_window(PEEK_EXIT_EDGE));
        let mut s = Sidebar::first_run();
        assert!(!s.pointer_left_window(PEEK_EXIT_EDGE + 1.0));
        assert!(!s.is_peeking());
    }

    #[test]
    fn leaving_elsewhere_never_peeks_an_expanded_sidebar() {
        let mut s = Sidebar::default();
        assert!(!s.pointer_left_window(-5.0));
        assert!(!s.is_peeking());
    }

    #[test]
    fn toggling_ends_the_peek() {
        let mut s = Sidebar::default();
        s.toggle_compact();
        s.pointer_moved(0.0);
        s.toggle_compact();
        assert!(!s.is_peeking());
        assert_eq!(s.mode(), SidebarMode::Expanded);
    }

    #[test]
    fn width_is_clamped() {
        let mut s = Sidebar::default();
        s.set_width(10.0);
        assert!((s.width() - MIN_WIDTH).abs() < f64::EPSILON);
        s.set_width(9_000.0);
        assert!((s.width() - MAX_WIDTH).abs() < f64::EPSILON);
    }
}
