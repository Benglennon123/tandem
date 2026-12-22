//! A page's frame, kept as a small JPEG: when its tab leaves the screen, so the
//! chrome can show it at once if the tab is unloaded and the human comes back,
//! and once a page has loaded, so it can show while the page loads again later.
//!
//! The page is first asked from inside its main frame whether it is at its top
//! and holds a secret field, see [`super::frame_check`]. Pages that must never be
//! kept are refused, see [`crate::frame_guard`]. The pixels come from the page's
//! compositor surface through [`CAPTURE`], which tandem's CEF patch answers in the
//! browser process. `Page.captureScreenshot` cost renderer memory that never came
//! back: its clip emulates another viewport and draws the page again, and its
//! DevTools session stayed attached for the browser's life. So the page's
//! renderer is never touched. The message observer the reply needs lives in the
//! browser process only and is removed again at once.

use std::time::Duration;

use serde_json::json;

use super::{BrowserHandle, devtools, frame_check, no_store, post_to_ui};
use crate::agent::capture;

/// How long a capture may take before it is given up.
const TIMEOUT: Duration = Duration::from_millis(400);

/// JPEG quality. The frame shows for a moment, until the page paints.
const QUALITY: u32 = 70;

/// The widest frame kept, in pixels.
const MAX_WIDTH: u32 = 1600;

/// The tallest frame kept, in pixels.
const MAX_HEIGHT: u32 = 4000;

/// Not a protocol method: tandem's CEF patch copies the page's surface for it,
/// as Chrome does for its tab thumbnails, scaled in the GPU and encoded off the
/// UI thread. It opens no DevTools session, so the page's renderer is never
/// touched. See `scripts/release/cef-patches/0007-capture-surface.patch`.
const CAPTURE: &str = "Tandem.captureSurface";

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
            Want::Frame,
            move |live| {
                if still_hidden() {
                    live.set_hidden(true);
                }
            },
            done,
        );
    }

    /// Captures the page as [`Self::hide_after_capture`] does and leaves it shown.
    /// It also asks whether the page holds unsent input, see [`Self::holds_input`],
    /// even one that said `no-store`, which gives no frame. For a page nobody can
    /// see that may unload.
    pub fn capture_shown(&self, done: impl FnOnce(Option<PageFrame>) + Send + 'static) {
        capture(self.handle(), Want::Input, |_| {}, done);
    }
}

impl BrowserHandle {
    /// Captures the page as it is on screen now, as
    /// [`super::EmbeddedBrowser::hide_after_capture`] does, but only if it is
    /// scrolled to the top, and leaves it shown. For a page the human may open
    /// again. Calls `done` on the UI thread.
    pub fn capture_at_top(&self, done: impl FnOnce(Option<PageFrame>) + Send + 'static) {
        capture(self.clone(), Want::TopFrame, |_| {}, done);
    }
}

/// What a capture is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Want {
    /// The frame, wherever the page is scrolled.
    Frame,
    /// The frame, only if the page is scrolled to the top.
    TopFrame,
    /// Whether the page holds unsent input, and the frame if it may be kept.
    Input,
}

/// Captures `handle`'s page on a thread of its own, then runs `then` on the
/// live browser and `done` with the frame, both on the UI thread.
fn capture(
    handle: BrowserHandle,
    want: Want,
    then: impl FnOnce(&super::LiveBrowser) + Send + 'static,
    done: impl FnOnce(Option<PageFrame>) + Send + 'static,
) {
    // A new answer replaces the last one. A page not asked holds unknown input.
    if let Some(live) = handle.slot.live() {
        frame_check::unasked(live.id());
    }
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
    if owned || (no_store && want != Want::Input) {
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
                    tokio::time::timeout(TIMEOUT, capture_now(handle.clone(), want, no_store))
                        .await
                        .ok()
                        .flatten()
                })
            });
            devtools::unobserve(&handle);
            finish(handle, taken);
        });
    if let Err(error) = spawned {
        tracing::debug!(%error, "frame not captured");
    }
}

async fn capture_now(handle: BrowserHandle, want: Want, no_store: bool) -> Option<Taken> {
    let check = frame_check::ask(&handle).await?;
    if no_store || (want == Want::TopFrame && !check.at_top) {
        return None;
    }
    if check.secret {
        tracing::debug!("frame refused: a secret field is in use");
        return None;
    }
    let tools = devtools::DevTools::attach(handle).await.ok()?;
    let reply = match tools.call(CAPTURE, params()).await {
        Ok(reply) => reply,
        Err(error) => {
            warn_unpatched(&error.to_string());
            return None;
        }
    };
    let jpeg = capture::image(&reply).ok()?;
    Some(Taken {
        jpeg,
        at_top: check.at_top,
    })
}

/// A CEF built without patch 0007 sends [`CAPTURE`] on to Chromium, which does
/// not know it, so no frame is ever kept. Says so once.
fn warn_unpatched(error: &str) {
    static WARNED: std::sync::Once = std::sync::Once::new();
    if is_unknown_method(error) {
        WARNED.call_once(|| {
            tracing::warn!(
                "frames are off: this CEF lacks tandem's capture patch 0007, rebuild it"
            );
        });
    } else {
        tracing::debug!(%error, "frame not captured");
    }
}

/// True for Chromium's answer to a method it does not know.
fn is_unknown_method(error: &str) -> bool {
    error.contains("wasn't found") || error.contains("not found")
}

/// The capture's parameters: the whole view, at most [`MAX_WIDTH`] pixels wide
/// and never more than one pixel per CSS pixel.
fn params() -> serde_json::Value {
    json!({ "maxWidth": MAX_WIDTH, "maxHeight": MAX_HEIGHT, "quality": QUALITY })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capture_is_small_and_bounded() {
        let p = params();
        assert_eq!(p["maxWidth"], 1600);
        assert_eq!(p["maxHeight"], 4000);
        assert_eq!(p["quality"], 70);
    }

    #[test]
    fn an_unpatched_cef_is_told_apart() {
        assert!(is_unknown_method(
            "Tandem.captureSurface: 'Tandem.captureSurface' wasn't found"
        ));
        assert!(!is_unknown_method("Tandem.captureSurface: capture failed"));
    }
}
