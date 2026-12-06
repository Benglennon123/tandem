//! A page's last frame, kept as a small JPEG when its tab leaves the screen, so
//! the chrome can show it at once if the tab is unloaded and the human comes
//! back. See `docs/adr/0061-last-frame-on-for-everyone.md`.
//!
//! The capture goes through in-process DevTools, the one way to read a windowed
//! browser's pixels, from the page's compositor surface. The observer it needs is
//! removed again at once, so a human's page keeps no DevTools session. Pages
//! that must never be kept are refused, see [`crate::frame_guard`].

use std::time::Duration;

use serde_json::json;

use super::{BrowserHandle, devtools, no_store, post_to_ui};
use crate::agent::capture;
use crate::frame_guard;

/// How long a capture may take before it is given up.
const TIMEOUT: Duration = Duration::from_millis(400);

/// JPEG quality. The frame shows for a moment, until the page paints.
const QUALITY: u32 = 70;

/// The widest frame kept, in CSS pixels.
const MAX_WIDTH: f64 = 1600.0;

impl super::EmbeddedBrowser {
    /// Captures the page as it is on screen now, at one image pixel per CSS
    /// pixel, then tells Chromium the page is hidden if `still_hidden` says so.
    /// Calls `done` on the UI thread with the JPEG and the page's URL, or with
    /// `None` if it failed, took too long, an agent drives the page, the page
    /// said `no-store`, or a password or one-time code field is in use. Hiding
    /// waits for the capture, since a hidden page drops its frame.
    pub fn hide_after_capture(
        &self,
        still_hidden: impl FnOnce() -> bool + Send + 'static,
        done: impl FnOnce(Option<(Vec<u8>, String)>) + Send + 'static,
    ) {
        let handle = self.handle();
        let owned = handle.owner.lock().map(|o| o.is_some()).unwrap_or(true);
        let no_store = handle.slot.live().is_none_or(|b| no_store::marked(b.id()));
        let finish = move |handle: BrowserHandle, jpeg: Option<Vec<u8>>| {
            let slot = handle.slot.clone();
            post_to_ui(move || {
                // The page's address, read here on the UI thread, goes with it.
                let url = slot.live().and_then(|live| live.url());
                slot.run(move |live| {
                    if still_hidden() {
                        live.set_hidden(true);
                    }
                });
                done(jpeg.zip(url));
            });
        };
        if owned || no_store {
            finish(handle, None);
            return;
        }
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
    let check = tools
        .call("Runtime.evaluate", frame_guard::secret_check())
        .await
        .ok()?;
    if frame_guard::shows_secret(&check) {
        tracing::debug!("last frame refused: a secret field is in use");
        return None;
    }
    let metrics = tools.call("Page.getLayoutMetrics", json!({})).await.ok()?;
    let layout = capture::layout(&metrics)?;
    let reply = tools
        .call("Page.captureScreenshot", params(&layout))
        .await
        .ok()?;
    capture::image(&reply).ok()
}

/// The capture: the visible viewport, at most [`MAX_WIDTH`] CSS pixels wide, one
/// image pixel per CSS pixel or fewer.
fn params(layout: &capture::Layout) -> serde_json::Value {
    let view = layout.viewport;
    let device = if layout.device_scale > 0.0 {
        layout.device_scale
    } else {
        1.0
    };
    let shrink = (MAX_WIDTH / view.width.max(1.0)).min(1.0);
    json!({
        "format": "jpeg",
        "quality": QUALITY,
        "clip": {
            "x": view.x, "y": view.y, "width": view.width, "height": view.height,
            "scale": shrink / device,
        },
        "fromSurface": true,
        "optimizeForSpeed": true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_is_the_viewport_at_one_pixel_per_css_pixel() {
        let layout = capture::Layout {
            viewport: capture::Area {
                x: 0.0,
                y: 300.0,
                width: 1280.0,
                height: 800.0,
            },
            content_width: 1280.0,
            content_height: 4000.0,
            device_scale: 2.0,
        };
        let p = params(&layout);
        assert_eq!(p["clip"]["y"], 300.0);
        assert_eq!(p["clip"]["scale"], 0.5);
        let wide = capture::Layout {
            viewport: capture::Area {
                width: 3200.0,
                ..layout.viewport
            },
            ..layout
        };
        assert_eq!(params(&wide)["clip"]["scale"], 0.25);
    }
}
