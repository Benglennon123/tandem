//! Veils over new browsers, so a page in dark mode never flashes light.
//!
//! Each browser gets a [`PageVeil`] when it is made. The veil lifts when the
//! first real page commits or fails. A blank tab keeps it, so it shows the page
//! sheet and not Chromium's light canvas. A tab loading again with its last
//! frame (see [`crate::last_frames`]) shows that frame instead, until the page
//! first paints, finishes loading or fails. Everything runs on the main thread.

use std::{cell::RefCell, collections::HashMap};

use objc2::MainThreadMarker;
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_ui_mac::mac::PageVeil;

/// A tab's veil, and whether it shows the tab's last frame.
struct Veil {
    veil: PageVeil,
    frame: bool,
}

thread_local! {
    static VEILS: RefCell<HashMap<TabId, Veil>> = RefCell::new(HashMap::new());
}

/// True for a URL that shows nothing: the page sheet should stay.
fn is_blank(url: &str) -> bool {
    url.is_empty() || url == "about:blank"
}

/// Covers `view`, the one the tab's new browser fills, with the tab's last
/// frame if one was kept. Replaces any older veil.
pub(crate) fn cover(tab: TabId, view: &NSView, mtm: MainThreadMarker) {
    let frame = crate::last_frames::take(tab);
    let veil = match &frame {
        Some(jpeg) => PageVeil::cover_with_frame(mtm, view, jpeg),
        None => PageVeil::cover(mtm, view),
    };
    let veil = Veil {
        veil,
        frame: frame.is_some(),
    };
    let old = VEILS.with(|v| v.borrow_mut().insert(tab, veil));
    drop(old);
}

/// The tab's browser arrived and added its own view. Keep the veil above it.
pub(crate) fn browser_arrived(tab: TabId) {
    VEILS.with(|v| {
        if let Some(veil) = v.borrow().get(&tab) {
            veil.veil.raise();
        }
    });
}

/// A document committed in the tab. A real page lifts the veil, unless it shows
/// the last frame: that waits for the first paint.
pub(crate) fn load_started(tab: TabId, url: &str) {
    let frame = VEILS.with(|v| v.borrow().get(&tab).is_some_and(|veil| veil.frame));
    if !is_blank(url) && !frame {
        lift(tab);
    }
}

/// The tab's page first painted, or finished loading. Lifts any veil.
pub(crate) fn painted(tab: TabId) {
    lift(tab);
}

/// The tab's page finished loading. Lifts a veil showing the last frame, in
/// case the page never painted.
pub(crate) fn loaded(tab: TabId) {
    let frame = VEILS.with(|v| v.borrow().get(&tab).is_some_and(|veil| veil.frame));
    if frame {
        lift(tab);
    }
}

/// Lifts the tab's veil, if it has one. A failed load does this too, since its
/// problem page covers the tab on its own.
pub(crate) fn lift(tab: TabId) {
    let veil = VEILS.with(|v| v.borrow_mut().remove(&tab));
    if let Some(veil) = veil {
        veil.veil.lift();
    }
}

/// Forgets a closed tab and removes its veil at once.
pub(crate) fn detach(tab: TabId) {
    let gone = VEILS.with(|v| v.borrow_mut().remove(&tab));
    drop(gone);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_blank_urls_keep_the_veil() {
        assert!(is_blank(""));
        assert!(is_blank("about:blank"));
        assert!(!is_blank("https://www.youtube.com/"));
        assert!(!is_blank("about:blank#x"));
    }
}
