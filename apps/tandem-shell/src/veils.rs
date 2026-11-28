//! Veils over new browsers, so a page in dark mode never flashes light.
//!
//! Each browser gets a [`PageVeil`] when it is made. The veil lifts when the
//! first real page commits or fails. A blank tab keeps it, so it shows the page
//! sheet and not Chromium's light canvas. Everything runs on the main thread.

use std::{cell::RefCell, collections::HashMap};

use objc2::MainThreadMarker;
use objc2_app_kit::NSView;
use tandem_core::TabId;
use tandem_ui_mac::mac::PageVeil;

thread_local! {
    static VEILS: RefCell<HashMap<TabId, PageVeil>> = RefCell::new(HashMap::new());
}

/// True for a URL that shows nothing: the page sheet should stay.
fn is_blank(url: &str) -> bool {
    url.is_empty() || url == "about:blank"
}

/// Covers `view`, the one the tab's new browser fills. Replaces any older veil.
pub(crate) fn cover(tab: TabId, view: &NSView, mtm: MainThreadMarker) {
    let veil = PageVeil::cover(mtm, view);
    let old = VEILS.with(|v| v.borrow_mut().insert(tab, veil));
    drop(old);
}

/// The tab's browser arrived and added its own view. Keep the veil above it.
pub(crate) fn browser_arrived(tab: TabId) {
    VEILS.with(|v| {
        if let Some(veil) = v.borrow().get(&tab) {
            veil.raise();
        }
    });
}

/// A document committed in the tab. A real page lifts the veil.
pub(crate) fn load_started(tab: TabId, url: &str) {
    if !is_blank(url) {
        lift(tab);
    }
}

/// Lifts the tab's veil, if it has one. A failed load does this too, since its
/// problem page covers the tab on its own.
pub(crate) fn lift(tab: TabId) {
    let veil = VEILS.with(|v| v.borrow_mut().remove(&tab));
    if let Some(veil) = veil {
        veil.lift();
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
