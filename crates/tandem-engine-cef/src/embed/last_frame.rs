//! A page's last frame, kept as a small JPEG when its tab unloads, so the
//! chrome can show it at once when the human comes back. See `TANDEM_LAST_FRAME` in `tandem_core::flags`.
//!
//! The capture goes through in-process DevTools, the one way to read a windowed
//! browser's pixels, from the page's compositor surface. The observer it needs is
//! removed again at once, so a human's page keeps no DevTools session.

use std::time::Duration;

use serde_json::json;

use super::{BrowserHandle, devtools, post_to_ui};
use crate::agent::capture;
use crate::frame_shrink;

/// How long a capture may take before it is given up.
const TIMEOUT: Duration = Duration::from_millis(400);

impl super::EmbeddedBrowser {
    /// Shows the hidden page for a moment, captures it at one image pixel per
    /// CSS pixel, and hides it again. Calls `done` on the UI thread with the
    /// JPEG, or with `None` if it failed, took too long, or an agent drives the
    /// page. Call it just before the page closes, as its tab unloads: whatever
    /// the capture leaves in the renderer and the GPU process goes with the
    /// page. Capturing at every tab switch instead cost about 90 MB of GPU
    /// memory at 60 tabs.
    pub fn capture_before_close(&self, done: impl FnOnce(Option<Vec<u8>>) + Send + 'static) {
        let handle = self.handle();
        let owned = handle.owner.lock().map(|o| o.is_some()).unwrap_or(true);
        let finish = move |handle: BrowserHandle, jpeg: Option<Vec<u8>>| {
            let slot = handle.slot.clone();
            post_to_ui(move || {
                slot.run(|live| live.set_hidden(true));
                done(jpeg);
            });
        };
        if owned {
            finish(handle, None);
            return;
        }
        // A hidden page has no frame. Shown, it draws one, which the capture
        // waits for.
        handle.slot.run(|live| live.set_hidden(false));
        let spawned = std::thread::Builder::new()
            .name("tandem-last-frame".to_owned())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build();
                let jpeg = runtime.ok().and_then(|rt| {
                    rt.block_on(async {
                        tokio::time::timeout(TIMEOUT, capture_now(handle.clone()))
                            .await
                            .ok()
                            .flatten()
                    })
                });
                devtools::release(&handle);
                finish(handle, jpeg);
            });
        if let Err(error) = spawned {
            tracing::debug!(%error, "last frame not captured");
        }
    }
}

async fn capture_now(handle: BrowserHandle) -> Option<Vec<u8>> {
    let tools = devtools::DevTools::attach(handle).await.ok()?;
    let metrics = tools.call("Page.getLayoutMetrics", json!({})).await.ok()?;
    let layout = capture::layout(&metrics)?;
    let reply = tools.call("Page.captureScreenshot", params()).await.ok()?;
    let jpeg = capture::image(&reply).ok()?;
    frame_shrink::shrink(&jpeg, layout.device_scale)
}

/// The capture: the surface as it is, at device pixels, with no clip. A clip
/// would make Chromium draw the page again at another scale (see
/// [`frame_shrink`]). The quality is high, since the frame is encoded again.
fn params() -> serde_json::Value {
    json!({
        "format": "jpeg",
        "quality": 90,
        "fromSurface": true,
        "optimizeForSpeed": true,
    })
}
