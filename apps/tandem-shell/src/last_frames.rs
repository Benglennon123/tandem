//! Each hidden tab's last frame, so an unloaded tab shows it at once when the
//! human comes back, behind `TANDEM_LAST_FRAME`.
//!
//! When a tab leaves the screen its page is captured as a small JPEG, about 100
//! KB, before Chromium is told it is hidden. The frame is dropped when the tab
//! shows again live, or closes. When an unloaded tab loads again, its veil shows
//! the frame until the new page first paints. See [`crate::veils`].
//! Everything here runs on the main thread.

use std::cell::RefCell;
use std::collections::HashMap;

use tandem_core::TabId;
use tandem_core::flags::LAST_FRAME;

thread_local! {
    static FRAMES: RefCell<HashMap<TabId, Vec<u8>>> = RefCell::new(HashMap::new());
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
