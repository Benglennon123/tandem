//! The broker's engine: agent tabs open in the chrome.
//!
//! An agent's `open_tab` becomes a tab in the agent group of the normal window the
//! human used last, under the broker's tab ID, so takeover and hand back reach the
//! right tab. Its page loads at once, shown or not, and the agent drives it through
//! [`AgentPage`]. Opening a tab never takes focus. Dropping the page, as
//! `close_tab` does, closes the tab.

use async_trait::async_trait;
use tandem_core::{
    Action, ActionResult, EngineKind, Screenshot, ScreenshotOptions, Snapshot, SnapshotOptions,
    TabId,
};
use tandem_engine::{EngineBackend, EngineError, OpenPage, Page};
use tandem_engine_cef::agent::AgentPage;
use tandem_engine_cef::embed::post_to_ui;
use tokio::sync::oneshot;

/// Opens agent tabs in the chrome.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct AgentTabs;

#[async_trait]
impl EngineBackend for AgentTabs {
    fn kind(&self) -> EngineKind {
        EngineKind::Cef
    }

    async fn open_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError> {
        let OpenPage { tab, owner, .. } = request;
        // The session is not wired into CEF's cookie manager yet. Agent tabs use the
        // profile's request context, as the human's tabs do.
        let (tx, rx) = oneshot::channel();
        let agent = owner.agent.clone();
        let posted = post_to_ui(move || {
            let _ = tx.send(crate::chrome::open_agent_tab(tab, &agent));
        });
        if !posted {
            return Err(EngineError::Unsupported {
                engine: EngineKind::Cef,
                what: "cef runtime not running".to_owned(),
            });
        }
        let browser = rx.await.ok().flatten().ok_or(EngineError::Closed)?;
        tracing::info!(%tab, "agent tab opened in the chrome");
        Ok(Box::new(ChromeAgentPage {
            tab,
            page: AgentPage::new(browser, owner),
        }))
    }
}

/// An agent's page in a chrome tab. Closes the tab when dropped.
struct ChromeAgentPage {
    tab: TabId,
    page: AgentPage,
}

#[async_trait]
impl Page for ChromeAgentPage {
    async fn act(&mut self, action: Action) -> Result<ActionResult, EngineError> {
        self.page.act(action).await
    }

    async fn snapshot(&mut self, options: SnapshotOptions) -> Result<Snapshot, EngineError> {
        self.page.snapshot(options).await
    }

    async fn screenshot(&mut self, options: ScreenshotOptions) -> Result<Screenshot, EngineError> {
        self.page.screenshot(options).await
    }
}

impl Drop for ChromeAgentPage {
    fn drop(&mut self) {
        let tab = self.tab;
        // The tab may be gone already, if the human closed it.
        post_to_ui(move || crate::chrome::close_agent_tab(tab));
    }
}
