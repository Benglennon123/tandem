//! HTML fullscreen: a page asked to fill the screen, as a video player's
//! fullscreen button does.
//!
//! The page covers the whole screen. The window goes into native fullscreen for
//! it, unless you already had it there, and its empty toolbar hides. A visible
//! toolbar stays pinned above the content in native fullscreen, which showed as
//! a gray bar over the video. Leaving puts back exactly what entering changed.

use tandem_core::TabId;

/// A tab showing HTML fullscreen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageFullscreen {
    /// The tab whose page fills the screen.
    pub tab: TabId,
    /// True if the window went into native fullscreen for the page.
    pub entered_native: bool,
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
}

impl PageFullscreen {
    /// A page in `tab` enters fullscreen. `window_native` is whether the window
    /// is in native fullscreen already.
    pub fn enter(tab: TabId, window_native: bool) -> Self {
        Self {
            tab,
            entered_native: !window_native,
        }
    }

    /// True if entering has to put the window into native fullscreen.
    pub fn enters_native(&self) -> bool {
        self.entered_native
    }

    /// True if leaving for `why` has to take the window out of native
    /// fullscreen. Only when we put it there, and it is still there.
    pub fn leaves_native(&self, why: LeaveReason, window_native: bool) -> bool {
        self.entered_native && window_native && why != LeaveReason::WindowLeft
    }

    /// True if the page has to be told to leave. It already knows when it left
    /// on its own.
    pub fn tells_page(why: LeaveReason) -> bool {
        why != LeaveReason::Page
    }
}

/// Whether the window's toolbar shows. It hides while a page is fullscreen, so
/// nothing sits above the page.
pub fn toolbar_visible(fullscreen: Option<&PageFullscreen>) -> bool {
    fullscreen.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> TabId {
        TabId::new()
    }

    #[test]
    fn a_windowed_page_takes_the_window_into_native_fullscreen() {
        let f = PageFullscreen::enter(tab(), false);
        assert!(f.enters_native());
        assert!(f.leaves_native(LeaveReason::Page, true));
        assert!(f.leaves_native(LeaveReason::TabHidden, true));
    }

    #[test]
    fn a_window_already_fullscreen_stays_fullscreen() {
        let f = PageFullscreen::enter(tab(), true);
        assert!(!f.enters_native());
        assert!(!f.leaves_native(LeaveReason::Page, true));
        assert!(!f.leaves_native(LeaveReason::TabHidden, true));
    }

    #[test]
    fn a_window_you_took_out_is_not_toggled_again() {
        let f = PageFullscreen::enter(tab(), false);
        assert!(!f.leaves_native(LeaveReason::WindowLeft, false));
        assert!(!f.leaves_native(LeaveReason::WindowLeft, true));
        assert!(!f.leaves_native(LeaveReason::Page, false));
    }

    #[test]
    fn the_page_is_told_unless_it_left_itself() {
        assert!(!PageFullscreen::tells_page(LeaveReason::Page));
        assert!(PageFullscreen::tells_page(LeaveReason::TabHidden));
        assert!(PageFullscreen::tells_page(LeaveReason::WindowLeft));
    }

    #[test]
    fn the_toolbar_hides_while_a_page_is_fullscreen() {
        let f = PageFullscreen::enter(tab(), false);
        assert!(!toolbar_visible(Some(&f)));
        assert!(toolbar_visible(None));
    }
}
