//! Keeps agents off the browser's own pages, such as `chrome://webrtc-internals`,
//! which can show other tabs' data. `navigate` refuses them before they reach the
//! engine, and the broker never hands over a tab on one. This is the last check, for
//! a tab that reaches one anyway: back or forward through its history, or the human
//! going there before giving the tab back. See ADR 0066.

use tandem_core::nav::is_browser_page;
use tandem_engine::EngineError;

use super::page::AgentPage;

/// Why the agent cannot use the page.
const ON_BROWSER_PAGE: &str = "this tab shows a browser page, which only the human may use. \
     Navigate it to a web page, or open another tab";

impl AgentPage {
    /// Refuses while the page showing now is one of the browser's own.
    pub(super) async fn off_browser_pages(&self) -> Result<(), EngineError> {
        let url = self.browser.call(|live| live.url()).await?;
        if url.as_deref().is_some_and(is_browser_page) {
            tracing::info!("refused an agent call on a browser page");
            return Err(EngineError::Refused(ON_BROWSER_PAGE.to_owned()));
        }
        Ok(())
    }
}
