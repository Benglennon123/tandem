//! Sidebar state: expanded, compact, and the hover peek in compact mode.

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
}

impl Default for Sidebar {
    fn default() -> Self {
        Self {
            mode: SidebarMode::Expanded,
            peeking: false,
            width: DEFAULT_WIDTH,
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

    /// Feeds the pointer's distance from the window's left edge. Returns true if the peek changed.
    pub fn pointer_moved(&mut self, x: f64) -> bool {
        if !self.is_compact() {
            return false;
        }
        let peek = if self.peeking {
            x <= self.width + PEEK_RELEASE
        } else {
            x <= PEEK_EDGE
        };
        self.set_peeking(peek)
    }

    /// The pointer left the window. Ends the peek unless it left past the left edge.
    pub fn pointer_left_window(&mut self, x: f64) -> bool {
        if x <= 0.0 {
            return false;
        }
        self.set_peeking(false)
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
