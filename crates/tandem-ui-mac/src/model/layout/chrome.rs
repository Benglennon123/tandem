//! Where the window's big pieces go: the sidebar, the page sheet and whether
//! the traffic lights show.
//!
//! The sidebar sits on the left or right edge. On the left the traffic lights
//! live in its top row. On the right they stay at the window's top left, over a
//! strip of paper above the page sheet. On top the sidebar is the tab strip, a
//! band across the window with the lights at its left end, and the sheet sits
//! under it.

use super::{CONTENT_INSET, CONTENT_RADIUS, PEEK_HIDE_GAP, Rect, STRIP_HEIGHT, TRAFFIC_LIGHT_ZONE};
use crate::model::sidebar::{Sidebar, SidebarSide};

/// Top of the page sheet when the sidebar is on the right: room for the traffic
/// lights above it, so the sheet lines up with the address bar.
pub const RIGHT_LIGHTS_TOP: f64 = TRAFFIC_LIGHT_ZONE;

/// Where the window's big pieces go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeLayout {
    /// Sidebar frame. Off screen past its edge when hidden.
    pub sidebar: Rect,
    /// Sidebar corner radius. Zero when it sits flush with the window.
    pub sidebar_radius: f64,
    /// True when the sidebar floats over content and casts a shadow.
    pub sidebar_floats: bool,
    /// Page content frame.
    pub content: Rect,
    /// Page content corner radius.
    pub content_radius: f64,
    /// True when content is inset and casts a shadow.
    pub content_inset: bool,
    /// True when the window's traffic lights should show.
    pub traffic_lights: bool,
}

/// Lays out the window for a size and sidebar state.
///
/// The traffic lights show while the sidebar does, except in native
/// fullscreen, where macOS hides them.
#[must_use]
pub fn chrome_layout(width: f64, height: f64, sidebar: &Sidebar, fullscreen: bool) -> ChromeLayout {
    if sidebar.side().is_top() {
        return strip_layout(width, height, sidebar, fullscreen);
    }
    let w = sidebar.width();
    let right = sidebar.side() == SidebarSide::Right;
    if !sidebar.is_compact() {
        // On the right, the traffic lights need room above the sheet.
        let top = if right && !fullscreen {
            RIGHT_LIGHTS_TOP
        } else {
            CONTENT_INSET
        };
        let content_width = (width - w - CONTENT_INSET).max(0.0);
        let (sidebar_x, content_x) = if right {
            (width - w, CONTENT_INSET)
        } else {
            (0.0, w)
        };
        return ChromeLayout {
            sidebar: Rect::new(sidebar_x, 0.0, w, height),
            sidebar_radius: 0.0,
            sidebar_floats: false,
            content: Rect::new(
                content_x,
                top,
                content_width,
                (height - top - CONTENT_INSET).max(0.0),
            ),
            content_radius: CONTENT_RADIUS,
            content_inset: true,
            traffic_lights: !fullscreen,
        };
    }
    // The peek covers the window's full height, flush with its edge, so it
    // reads as the sidebar sliding back rather than a panel inside the window.
    let x = match (right, sidebar.is_peeking()) {
        (false, true) => 0.0,
        (false, false) => -w - PEEK_HIDE_GAP,
        (true, true) => width - w,
        (true, false) => width + PEEK_HIDE_GAP,
    };
    ChromeLayout {
        sidebar: Rect::new(x, 0.0, w, height),
        sidebar_radius: 0.0,
        sidebar_floats: true,
        content: Rect::new(0.0, 0.0, width, height),
        content_radius: 0.0,
        content_inset: false,
        traffic_lights: sidebar.is_peeking() && !fullscreen,
    }
}

/// The tab strip across the top. Expanded, the sheet sits under it. Compact,
/// it waits above the window and slides down over the page to peek.
fn strip_layout(width: f64, height: f64, sidebar: &Sidebar, fullscreen: bool) -> ChromeLayout {
    if !sidebar.is_compact() {
        return ChromeLayout {
            sidebar: Rect::new(0.0, 0.0, width, STRIP_HEIGHT),
            sidebar_radius: 0.0,
            sidebar_floats: false,
            content: Rect::new(
                CONTENT_INSET,
                STRIP_HEIGHT,
                (width - 2.0 * CONTENT_INSET).max(0.0),
                (height - STRIP_HEIGHT - CONTENT_INSET).max(0.0),
            ),
            content_radius: CONTENT_RADIUS,
            content_inset: true,
            traffic_lights: !fullscreen,
        };
    }
    let y = if sidebar.is_peeking() {
        0.0
    } else {
        -STRIP_HEIGHT - PEEK_HIDE_GAP
    };
    ChromeLayout {
        sidebar: Rect::new(0.0, y, width, STRIP_HEIGHT),
        sidebar_radius: 0.0,
        sidebar_floats: true,
        content: Rect::new(0.0, 0.0, width, height),
        content_radius: 0.0,
        content_inset: false,
        traffic_lights: sidebar.is_peeking() && !fullscreen,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right() -> Sidebar {
        let mut s = Sidebar::default();
        s.set_side(SidebarSide::Right);
        s
    }

    #[test]
    fn a_right_sidebar_sits_on_the_right_with_the_lights_above_the_sheet() {
        let l = chrome_layout(1200.0, 800.0, &right(), false);
        assert_eq!(l.sidebar, Rect::new(960.0, 0.0, 240.0, 800.0));
        assert_eq!(
            l.content,
            Rect::new(8.0, RIGHT_LIGHTS_TOP, 952.0, 800.0 - RIGHT_LIGHTS_TOP - 8.0)
        );
        assert!(l.content.max_x() <= l.sidebar.x);
        assert!(l.traffic_lights);
        // Fullscreen hides the lights, so the sheet takes the strip back.
        let full = chrome_layout(1200.0, 800.0, &right(), true);
        assert!((full.content.y - CONTENT_INSET).abs() < f64::EPSILON);
    }

    #[test]
    fn the_strip_runs_across_the_top_with_the_sheet_under_it() {
        let mut s = Sidebar::default();
        s.set_side(SidebarSide::Top);
        let l = chrome_layout(1200.0, 800.0, &s, false);
        assert_eq!(l.sidebar, Rect::new(0.0, 0.0, 1200.0, STRIP_HEIGHT));
        assert_eq!(
            l.content,
            Rect::new(8.0, STRIP_HEIGHT, 1184.0, 800.0 - STRIP_HEIGHT - 8.0)
        );
        assert!(l.traffic_lights && !l.sidebar_floats && l.content_inset);
    }

    #[test]
    fn a_compact_strip_hides_above_the_window_and_slides_down_to_peek() {
        let mut s = Sidebar::default();
        s.set_side(SidebarSide::Top);
        s.toggle_compact();
        let hidden = chrome_layout(1200.0, 800.0, &s, false);
        assert!(hidden.sidebar.max_y() < 0.0);
        assert!(!hidden.traffic_lights);
        assert_eq!(hidden.content, Rect::new(0.0, 0.0, 1200.0, 800.0));
        s.set_peeking(true);
        let peek = chrome_layout(1200.0, 800.0, &s, false);
        assert_eq!(peek.sidebar, Rect::new(0.0, 0.0, 1200.0, STRIP_HEIGHT));
        assert!(peek.sidebar_floats && peek.traffic_lights);
        assert_eq!(peek.content, hidden.content, "the page holds still");
    }

    #[test]
    fn a_right_sidebar_peeks_from_the_right_edge() {
        let mut s = right();
        s.toggle_compact();
        let hidden = chrome_layout(1200.0, 800.0, &s, false);
        assert!(hidden.sidebar.x > 1200.0);
        s.set_peeking(true);
        let peek = chrome_layout(1200.0, 800.0, &s, false);
        assert_eq!(peek.sidebar, Rect::new(960.0, 0.0, 240.0, 800.0));
        assert_eq!(peek.content, Rect::new(0.0, 0.0, 1200.0, 800.0));
    }
}
