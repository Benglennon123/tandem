//! HTML fullscreen: a page asked to fill the screen, as a video player's
//! fullscreen button does.
//!
//! The page covers the whole screen on the Space you are on. It never takes
//! the window into native fullscreen, whose move to a new Space slides the
//! whole screen sideways. A window that is not fullscreen grows to cover its
//! screen, with the Dock and menu bar out of the way. A window already in
//! native fullscreen keeps its frame, and the page covers it. Either way the
//! window's empty toolbar hides, so nothing sits above the page. Leaving puts
//! back exactly what entering changed. How it moves is in [`motion`].

pub mod motion;

use tandem_core::TabId;

/// Where a fullscreen page goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The window grows to cover its screen, on the current Space.
    Screen,
    /// The window was in native fullscreen already. The page covers it.
    InWindow,
}

/// A tab showing HTML fullscreen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageFullscreen {
    /// The tab whose page fills the screen.
    pub tab: TabId,
    /// Where the page went.
    pub stage: Stage,
}

/// Why a page leaves HTML fullscreen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeaveReason {
    /// The page left on its own: Esc, its exit button, or a script.
    Page,
    /// Another tab came to the front.
    TabHidden,
    /// You took the window out of native fullscreen.
    WindowLeft,
    /// The window is closing.
    WindowClosed,
}

impl PageFullscreen {
    /// A page in `tab` enters fullscreen. `window_native` is whether the window
    /// is in native fullscreen already.
    pub fn enter(tab: TabId, window_native: bool) -> Self {
        let stage = if window_native {
            Stage::InWindow
        } else {
            Stage::Screen
        };
        Self { tab, stage }
    }

    /// True if leaving for `why` ends the page's fullscreen. Leaving native
    /// fullscreen only matters when the page sits in a native window.
    pub fn leaves_for(&self, why: LeaveReason) -> bool {
        why != LeaveReason::WindowLeft || self.stage == Stage::InWindow
    }

    /// True if the page has to be told to leave. It already knows when it left
    /// on its own.
    pub fn tells_page(why: LeaveReason) -> bool {
        why != LeaveReason::Page
    }
}

/// Whether the window's toolbar shows. It hides while a page is fullscreen, or
/// the window fills its screen, so nothing sits above the page.
pub fn toolbar_visible(fullscreen: Option<&PageFullscreen>, window_fills_screen: bool) -> bool {
    fullscreen.is_none() && !window_fills_screen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> TabId {
        TabId::new()
    }

    #[test]
    fn a_windowed_page_covers_the_screen_without_native_fullscreen() {
        assert_eq!(PageFullscreen::enter(tab(), false).stage, Stage::Screen);
    }

    #[test]
    fn a_window_already_fullscreen_keeps_its_frame() {
        assert_eq!(PageFullscreen::enter(tab(), true).stage, Stage::InWindow);
    }

    #[test]
    fn leaving_native_fullscreen_only_ends_a_page_inside_it() {
        let screen = PageFullscreen::enter(tab(), false);
        let inside = PageFullscreen::enter(tab(), true);
        assert!(!screen.leaves_for(LeaveReason::WindowLeft));
        assert!(inside.leaves_for(LeaveReason::WindowLeft));
        for why in [
            LeaveReason::Page,
            LeaveReason::TabHidden,
            LeaveReason::WindowClosed,
        ] {
            assert!(screen.leaves_for(why) && inside.leaves_for(why));
        }
    }

    #[test]
    fn the_page_is_told_unless_it_left_itself() {
        assert!(!PageFullscreen::tells_page(LeaveReason::Page));
        assert!(PageFullscreen::tells_page(LeaveReason::TabHidden));
        assert!(PageFullscreen::tells_page(LeaveReason::WindowLeft));
        assert!(PageFullscreen::tells_page(LeaveReason::WindowClosed));
    }

    #[test]
    fn the_toolbar_hides_while_a_page_is_fullscreen() {
        let f = PageFullscreen::enter(tab(), false);
        assert!(!toolbar_visible(Some(&f), false));
        assert!(toolbar_visible(None, false));
    }

    #[test]
    fn the_toolbar_hides_while_the_window_fills_its_screen() {
        assert!(!toolbar_visible(None, true));
    }
}
