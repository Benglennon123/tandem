//! Freezing a hidden page that stays loaded, for resident apps
//! (`TANDEM_RESIDENT_APPS`).
//!
//! Sends `Tandem.freeze`, which CEF patch 0011 answers in the browser process
//! without a DevTools session, so it marks no tab. Chromium then runs no task in
//! the page until it is shown, which lets it run again by itself. It refuses a
//! page that plays or captures media, holds a device or a web lock, or has a
//! WebRTC connection, as Chrome's freezing policy does. Such a page stays live
//! and hidden. Either way the answer is logged as `what=resident freeze`.

use std::time::Duration;

use serde_json::json;

use super::{BrowserHandle, EmbeddedBrowser, devtools};

/// Not a protocol method. See the module doc.
const FREEZE: &str = "Tandem.freeze";

/// How long Chromium gets to answer before the answer is logged as missing.
const TIMEOUT: Duration = Duration::from_millis(500);

impl EmbeddedBrowser {
    /// Asks Chromium to freeze this hidden page. Does nothing to a shown page.
    pub fn freeze(&self) {
        let handle = self.handle();
        let spawned = std::thread::Builder::new()
            .name("tandem-freeze".to_owned())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_time()
                    .build();
                let frozen = runtime.ok().and_then(|rt| {
                    rt.block_on(async {
                        tokio::time::timeout(TIMEOUT, call(handle.clone()))
                            .await
                            .ok()
                            .flatten()
                    })
                });
                devtools::unobserve(&handle);
                tracing::info!(target: "tandem::perf", what = "resident freeze", ?frozen, "page asked to freeze");
            });
        if let Err(error) = spawned {
            tracing::debug!(%error, "freeze not sent");
        }
    }
}

/// Sends [`FREEZE`] and reads whether Chromium froze the page. `None` when it
/// did not answer, as a CEF without patch 0011.
async fn call(handle: BrowserHandle) -> Option<bool> {
    let tools = devtools::DevTools::attach(handle).await.ok()?;
    match tools.call(FREEZE, json!({ "frozen": true })).await {
        Ok(reply) => Some(frozen(&reply)),
        Err(error) => {
            tracing::debug!(%error, "no answer, is CEF patch 0011 missing?");
            None
        }
    }
}

/// Whether Chromium's answer says the page is frozen.
fn frozen(reply: &serde_json::Value) -> bool {
    reply["frozen"].as_bool().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_yes_counts() {
        assert!(frozen(&json!({ "frozen": true })));
        assert!(!frozen(&json!({ "frozen": false })));
        assert!(!frozen(&json!({})));
    }
}
