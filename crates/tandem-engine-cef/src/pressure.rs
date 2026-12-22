//! Asks Chromium to give back memory it keeps for speed, as macOS does when memory
//! runs low.
//!
//! On macOS a moderate memory pressure notification does one thing that shows: the
//! browser process writes the blobs it holds in memory to disk, once they come to
//! 5 MB or more. Blobs are bytes a page made itself, such as a picture from
//! `canvas.toBlob`. The benchmark fixtures draw their pictures that way, so there
//! it frees 75 to 90 MB. Few real pages do, and in the memory history of December
//! 16 to 21 2026 none of 1,697 reliefs freed 5 MB of the browser process. See
//! "What a relief frees" in docs/performance.md.
//!
//! Chromium 158 does not forward pressure to renderers on macOS. Decoded images
//! stay too: their manager only trims to half its 512 MB limit. A level of
//! `critical` leaves blobs alone, so it frees less.
//!
//! The notification goes through one page's DevTools and runs in the browser
//! process, so one page is enough.
//!
//! A protocol message opens a DevTools session on that page for its life, and
//! with CEF patch 0011 a page with one never shares its renderer. So when a
//! site's tabs share renderers ([`crate::share_renderers`]), the notification
//! goes as `Tandem.relieveMemory`, which the patched controller answers itself.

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
        method(tandem_core::flags::SHARE_RENDERERS.is_on()),
        json!({ "level": "moderate" }),
        None,
    );
    host.send_dev_tools_message(Some(&message));
    tracing::debug!(target: "tandem::perf", what = "memory relief", "asked chromium to free caches");
    true
}

/// The method that sends the notification: tandem's own when renderers are
/// shared, so no page gets a DevTools session for it.
fn method(sharing: bool) -> &'static str {
    if sharing {
        "Tandem.relieveMemory"
    } else {
        "Memory.simulatePressureNotification"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_renderers_relieve_memory_without_a_session() {
        assert_eq!(method(true), "Tandem.relieveMemory");
        assert_eq!(method(false), "Memory.simulatePressureNotification");
    }
}
