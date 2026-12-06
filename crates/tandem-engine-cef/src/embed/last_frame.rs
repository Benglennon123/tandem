//! A page's frame, kept as a small JPEG: when its tab leaves the screen, so the
//! chrome can show it at once if the tab is unloaded and the human comes back,
//! and once a page has loaded, so it can show while the page loads again later.
//! See `docs/adr/0061-last-frame-on-for-everyone.md`.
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

/// A captured frame.
#[derive(Debug, Clone)]
pub struct PageFrame {
    /// The picture.
    pub jpeg: Vec<u8>,
    /// The page's address when it was taken.
    pub url: String,
    /// The page was scrolled to the top, so the frame shows it as a fresh visit
    /// opens it.
    pub at_top: bool,
}

/// What a capture read before the address was added.
struct Taken {
    jpeg: Vec<u8>,
    at_top: bool,
}

impl super::EmbeddedBrowser {
    /// Captures the page as it is on screen now, at one image pixel per CSS
    /// pixel, then tells Chromium the page is hidden if `still_hidden` says so.
    /// Calls `done` on the UI thread with the frame, or with `None` if it
    /// failed, took too long, an agent drives the page, the page said
    /// `no-store`, or a password or one-time code field is in use. Hiding waits
    /// for the capture, since a hidden page drops its frame.
    pub fn hide_after_capture(
        &self,
        still_hidden: impl FnOnce() -> bool + Send + 'static,
        done: impl FnOnce(Option<PageFrame>) + Send + 'static,
    ) {
        capture(
            self.handle(),
            false,
            move |live| {
                if still_hidden() {
                    live.set_hidden(true);
                }
            },
            done,
        );
    }
}

impl BrowserHandle {
    /// Captures the page as it is on screen now, as
    /// [`super::EmbeddedBrowser::hide_after_capture`] does, but only if it is
    /// scrolled to the top, and leaves it shown. For a page the human may open
    /// again. Calls `done` on the UI thread.
    pub fn capture_at_top(&self, done: impl FnOnce(Option<PageFrame>) + Send + 'static) {
        capture(self.clone(), true, |_| {}, done);
    }
}

/// Captures `handle`'s page on a thread of its own, then runs `then` on the
/// live browser and `done` with the frame, both on the UI thread. With
/// `top_only`, a page scrolled away from the top is not captured.
fn capture(
    handle: BrowserHandle,
    top_only: bool,
    then: impl FnOnce(&super::LiveBrowser) + Send + 'static,
    done: impl FnOnce(Option<PageFrame>) + Send + 'static,
) {
    let owned = handle.owner.lock().map(|o| o.is_some()).unwrap_or(true);
    let no_store = handle.slot.live().is_none_or(|b| no_store::marked(b.id()));
    // The address as the capture starts. A page that moved on meanwhile may have
    // been captured as either page, so nothing is kept.
    let before = handle.url();
    let finish = move |handle: BrowserHandle, taken: Option<Taken>| {
        let slot = handle.slot.clone();
        post_to_ui(move || {
            // The page's address, read here on the UI thread, goes with it.
            let url = slot
                .live()
                .and_then(|live| live.url())
                .filter(|url| before.as_ref() == Some(url));
            slot.run(then);
            done(taken.zip(url).map(|(t, url)| PageFrame {
                jpeg: t.jpeg,
                url,
                at_top: t.at_top,
            }));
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
            let taken = runtime.ok().and_then(|rt| {
                rt.block_on(async {
                    tokio::time::timeout(TIMEOUT, capture_now(handle.clone(), top_only))
                        .await
                        .ok()
                        .flatten()
                })
            });
            devtools::release(&handle);
            finish(handle, taken);
        });
    if let Err(error) = spawned {
        tracing::debug!(%error, "frame not captured");
    }
}

async fn capture_now(handle: BrowserHandle, top_only: bool) -> Option<Taken> {
    let tools = devtools::DevTools::attach(handle).await.ok()?;
    let metrics = tools.call("Page.getLayoutMetrics", json!({})).await.ok()?;
    let layout = capture::layout(&metrics)?;
    let at_top = is_at_top(&layout);
    if top_only && !at_top {
        return None;
    }
    let check = tools
        .call("Runtime.evaluate", frame_guard::secret_check())
        .await
        .ok()?;
    if frame_guard::shows_secret(&check) {
        tracing::debug!("frame refused: a secret field is in use");
        return None;
    }
    let params = params(&layout);
    let reply = tools.call("Page.captureScreenshot", params).await.ok()?;
    let jpeg = capture::image(&reply).ok()?;
    Some(Taken { jpeg, at_top })
}

/// True when the page is scrolled to its top left.
fn is_at_top(layout: &capture::Layout) -> bool {
    layout.viewport.y.abs() < 1.0 && layout.viewport.x.abs() < 1.0
}

/// How much the capture shrinks the viewport: to [`MAX_WIDTH`] at most.
fn shrink(layout: &capture::Layout) -> f64 {
    (MAX_WIDTH / layout.viewport.width.max(1.0)).min(1.0)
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
    let shrink = shrink(layout);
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
        assert!(!is_at_top(&layout));
        let top = capture::Layout {
            viewport: capture::Area {
                y: 0.0,
                ..layout.viewport
            },
            ..layout
        };
        assert!(is_at_top(&top));
    }
}
