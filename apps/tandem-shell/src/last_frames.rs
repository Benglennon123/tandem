//! Each hidden tab's last frame, so an unloaded tab shows it at once when the
//! human comes back.
//!
//! When a tab leaves the screen its page is captured as a small JPEG, about 100
//! KB, before Chromium is told it is hidden. The rules for what is kept and when
//! it goes are in [`tandem_ui_mac::model::last_frame`]. Frames live in memory
//! only, never on disk, and never for a private window. When an unloaded tab
//! loads again, its veil shows the frame until the new page first paints. See
//! [`crate::veils`]. Everything here runs on the main thread.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use tandem_core::TabId;
use tandem_ui_mac::model::last_frame::LastFrames;

thread_local! {
    static FRAMES: RefCell<LastFrames> = RefCell::new(LastFrames::default());
}

/// Keeps frames long enough for tabs that unload `after` off screen.
pub(crate) fn set_unload_after(after: Option<Duration>) {
    FRAMES.with(|f| f.borrow_mut().set_unload_after(after));
}

/// Keeps `jpeg`, taken from the page at `url`, as `tab`'s last frame.
pub(crate) fn keep(tab: TabId, jpeg: Vec<u8>, url: &str) {
    let kb = jpeg.len() >> 10;
    let (kept, total_kb) = FRAMES.with(|f| {
        let mut frames = f.borrow_mut();
        frames.keep(tab, jpeg, url, Instant::now());
        (frames.len(), frames.bytes() >> 10)
    });
    tracing::debug!(%tab, kb, kept, total_kb, "last frame kept");
}

/// `tab`'s last frame, if it has one young enough to show. A tab loading ahead
/// on hover may unload again unopened, so the frame stays until the
/// tab shows live.
pub(crate) fn take(tab: TabId) -> Option<Vec<u8>> {
    FRAMES.with(|f| f.borrow().peek(tab, Instant::now()))
}

/// True when `tab` has a last frame young enough to show.
pub(crate) fn has(tab: TabId) -> bool {
    FRAMES.with(|f| f.borrow().has(tab, Instant::now()))
}

/// Drops `tab`'s last frame: it shows live again, closed, or moved profile.
pub(crate) fn forget(tab: TabId) {
    FRAMES.with(|f| f.borrow_mut().forget(tab));
}

/// Drops every last frame, for `why`: history was cleared, or memory is short.
pub(crate) fn forget_all(why: &'static str) {
    let kept = FRAMES.with(|f| {
        let mut frames = f.borrow_mut();
        let kept = frames.len();
        frames.forget_all();
        kept
    });
    if kept > 0 {
        tracing::debug!(kept, why, "last frames dropped");
    }
}

/// A page committed `url`. A sign-out drops its site's frames.
pub(crate) fn navigated(url: &str) {
    let gone = FRAMES.with(|f| f.borrow_mut().navigated(url));
    if gone > 0 {
        tracing::debug!(gone, "last frames dropped at a sign-out");
    }
}

/// Drops frames too old to show. Called once a minute.
pub(crate) fn expire() {
    FRAMES.with(|f| {
        let mut frames = f.borrow_mut();
        if !frames.is_empty() {
            frames.expire(Instant::now());
        }
    });
}
