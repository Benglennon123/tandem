//! Unloading a hidden tab and keeping its history, as Chrome's tab discarding
//! does. Behind `TANDEM_DISCARD_KEEPS_HISTORY`, with CEF patch 0009.
//!
//! An unloaded tab used to close its browser, and with it the back and forward
//! history and each entry's scroll and form state. Here the browser stays and
//! only its page goes: its view leaves the window and Chromium discards the
//! page. The main frame commits an empty document, its renderer ends once
//! nothing else uses it, and the navigation entries stay in the browser
//! process. Showing the tab again puts the same view in the new parent, and
//! Chromium loads the current entry again.
//!
//! [`DISCARD`] is no protocol method: the patched DevTools controller answers it
//! in the browser process without a session. See
//! `scripts/release/cef-patches/0009-discard-keeps-history.patch`. A CEF without
//! it answers with an error, and the tab closes as before.

use std::time::Duration;

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use serde_json::json;

use super::{BrowserHandle, EmbeddedBrowser, devtools, post_to_ui};

/// Not a protocol method. See the module doc.
const DISCARD: &str = "Tandem.discard";

/// The Chromium feature `WebContents::Discard` needs. tandem turns it on only
/// with the flag.
const FEATURE: &str = "WebContentsDiscard";

/// The Chromium feature to turn on when [`keeps_history`].
pub(crate) fn discard_feature() -> &'static str {
    FEATURE
}

/// How long Chromium gets to answer before the tab closes as before.
const TIMEOUT: Duration = Duration::from_millis(500);

/// True when unloaded tabs keep their browser and history,
/// `TANDEM_DISCARD_KEEPS_HISTORY=1`.
#[must_use]
pub fn keeps_history() -> bool {
    tandem_core::flags::DISCARD_KEEPS_HISTORY.is_on()
}

/// A tab's browser with its page discarded, or about to be, and its view out of
/// every window. Closes on drop.
#[derive(Debug)]
pub struct SetAside {
    page: EmbeddedBrowser,
    view: Retained<NSView>,
}

impl EmbeddedBrowser {
    /// Takes the browser's view out of its parent and asks Chromium to discard
    /// the page, keeping its history. The parent may then go. Hands the browser
    /// back when it cannot be set aside: it has not arrived yet, or the flag is
    /// off. Calls `refused` on the UI thread if Chromium would not discard it,
    /// as for a visible page, a navigation about to commit, or a CEF without
    /// patch 0009. The page is still loaded then, and should be closed.
    pub fn set_aside(self, refused: impl FnOnce() + Send + 'static) -> Result<SetAside, Self> {
        if !keeps_history() {
            return Err(self);
        }
        let Some(view) = self.slot.live().and_then(|live| live.view()) else {
            return Err(self);
        };
        view.removeFromSuperview();
        ask(self.handle(), refused);
        Ok(SetAside { page: self, view })
    }
}

impl SetAside {
    /// Puts the browser back to fill `parent`. Chromium loads the page again,
    /// at the entry it was on, once the page is shown.
    #[must_use]
    pub fn return_to(self, parent: &NSView) -> EmbeddedBrowser {
        parent.addSubview(&self.view);
        self.page.with_live(super::LiveBrowser::fill_parent);
        self.page
    }
}

/// Sends [`DISCARD`] on a thread of its own and calls `refused` on the UI
/// thread unless Chromium answers that the page is discarded.
fn ask(handle: BrowserHandle, refused: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("tandem-discard".to_owned())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build();
            let discarded = runtime.is_ok_and(|rt| {
                rt.block_on(async {
                    tokio::time::timeout(TIMEOUT, discard(handle.clone()))
                        .await
                        .unwrap_or(false)
                })
            });
            devtools::unobserve(&handle);
            if discarded {
                tracing::debug!("page discarded, history kept");
            } else {
                post_to_ui(refused);
            }
        });
    if let Err(error) = spawned {
        tracing::debug!(%error, "page not discarded");
    }
}

/// Asks Chromium to discard the page. True if it did.
async fn discard(handle: BrowserHandle) -> bool {
    let Ok(tools) = devtools::DevTools::attach(handle).await else {
        return false;
    };
    match tools.call(DISCARD, json!({})).await {
        Ok(reply) => discarded(&reply),
        Err(error) => {
            tracing::debug!(%error, "page not discarded, is CEF patch 0009 missing?");
            false
        }
    }
}

/// Whether Chromium's answer says the page is discarded.
fn discarded(reply: &serde_json::Value) -> bool {
    reply["discarded"].as_bool().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_counts() {
        assert!(discarded(&json!({ "discarded": true })));
        assert!(!discarded(&json!({ "discarded": false })));
        assert!(!discarded(&json!({})));
        assert!(!discarded(&json!({ "data": "x" })));
    }
}
