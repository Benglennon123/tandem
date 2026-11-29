//! Asks Chromium to give back memory it keeps for speed, as macOS does when memory
//! runs low.
//!
//! Chromium keeps decoded images, font and script caches, and freed pages around
//! after a page stops using them, until macOS says memory is getting tight. A
//! moderate memory pressure notification tells every process to drop them. The
//! decoded images of renderers sit in shared memory that the browser process
//! allocates, so they count toward the browser process's footprint, which is why
//! that process drops most. On the quick loop's fixture pages this freed about
//! 170 MB of 1540 MB, in November 2026: browser 92 MB, renderers 70 MB, GPU 25 MB.
//! See docs/performance.md.
//!
//! The notification goes through one page's DevTools, but Chromium sends it to
//! every process, so one page is enough. A level of `critical` freed less.

use cef::*;
use serde_json::json;

/// The DevTools message id. Its reply is not read, and agents' sessions ignore
/// replies they did not ask for.
const CALL: i32 = i32::MAX;

/// Sends one moderate memory pressure notification. Returns false if no browser
/// was open to send it through. Call on the UI thread.
pub fn relieve_memory() -> bool {
    let Some(host) = crate::browsers::any_browser().and_then(|b| b.host()) else {
        return false;
    };
    let message = crate::cdp::encode(
        CALL,
        "Memory.simulatePressureNotification",
        json!({ "level": "moderate" }),
        None,
    );
    host.send_dev_tools_message(Some(&message));
    tracing::debug!(target: "tandem::perf", what = "memory relief", "asked chromium to free caches");
    true
}
