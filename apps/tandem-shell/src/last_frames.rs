//! Each hidden tab's last frame, so an unloaded tab shows it at once when the
//! human comes back, behind `TANDEM_LAST_FRAME`.
//!
//! When a tab unloads, its page is shown off screen for a moment and captured as
//! a small JPEG, about 100 KB, then closed. Capturing at unload, not at every tab
//! switch, keeps it free: what a capture leaves in Chromium goes with the page.
//! The frame is dropped when the tab shows again live, or closes. When an unloaded tab loads again, its veil shows
//! the frame until the new page first paints. See [`crate::veils`].
//! Everything here runs on the main thread.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use tandem_core::TabId;
use tandem_core::flags::LAST_FRAME;
use tandem_engine_cef::embed::EmbeddedBrowser;

thread_local! {
    static FRAMES: RefCell<HashMap<TabId, Vec<u8>>> = RefCell::new(HashMap::new());
    /// Pages of unloaded tabs, kept open until their frame is read.
    static CLOSING: RefCell<HashMap<u64, EmbeddedBrowser>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// Reads `page`'s last frame as its tab unloads, then closes it. The frame is
/// kept for `tab` if `still_away` says the tab is not back on screen.
pub(crate) fn capture_and_close(
    tab: TabId,
    page: EmbeddedBrowser,
    still_away: impl FnOnce() -> bool + Send + 'static,
) {
    let key = NEXT.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    page.capture_before_close(move |jpeg| {
        let page = CLOSING.with(|c| c.borrow_mut().remove(&key));
        drop(page);
        if let Some(jpeg) = jpeg.filter(|_| still_away()) {
            keep(tab, jpeg);
        }
    });
    CLOSING.with(|c| c.borrow_mut().insert(key, page));
}

/// Whether last frames are kept.
pub(crate) fn enabled() -> bool {
    thread_local! {
        static ON: bool = LAST_FRAME.is_on();
    }
    ON.with(|on| *on)
}

/// Keeps `jpeg` as `tab`'s last frame.
pub(crate) fn keep(tab: TabId, jpeg: Vec<u8>) {
    tracing::debug!(%tab, kb = jpeg.len() >> 10, "last frame kept");
    FRAMES.with(|f| f.borrow_mut().insert(tab, jpeg));
}

/// Takes `tab`'s last frame, if it has one.
pub(crate) fn take(tab: TabId) -> Option<Vec<u8>> {
    FRAMES.with(|f| f.borrow_mut().remove(&tab))
}

/// Drops `tab`'s last frame: it shows live again, or closed.
pub(crate) fn forget(tab: TabId) {
    FRAMES.with(|f| f.borrow_mut().remove(&tab));
}
