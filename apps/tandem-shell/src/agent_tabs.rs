//! The broker's engine: agent tabs open in the chrome.
//!
//! An agent's `tandem.openTab()` becomes a tab in the agent group of the normal window the
//! human used last, under the broker's tab ID, so takeover and hand back reach the
//! right tab. Its page loads at once, shown or not, and the agent drives it through
//! [`AgentPage`]. Opening a tab never takes focus. Dropping the page, as
//! `tandem.closeTab` does, closes the tab.
//!
//! An agent may also take one of the human's tabs in a normal window. It stays where
//! it is, with its page and logins as they are, and dropping the page gives it back.
//!
//! Agent tabs and the human's tabs share the profile's request context, so they share
//! cookies, storage and logins. A login done in either is seen by both.

use async_trait::async_trait;
use tandem_core::{
    Action, ActionResult, EngineKind, Evaluate, HumanTab, Screenshot, ScreenshotOptions, Snapshot,
    SnapshotOptions, TabId,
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
        // Agent tabs use the profile's request context, as the human's tabs do, so
        // they share the human's logins. The broker's session is not used by CEF.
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
            taken: false,
        }))
    }

    async fn human_tabs(&self) -> Vec<HumanTab> {
        let (tx, rx) = oneshot::channel();
        if !post_to_ui(move || {
            let _ = tx.send(crate::chrome::human_tabs());
        }) {
            return Vec::new();
        }
        rx.await.unwrap_or_default()
    }

    async fn take_page(&self, request: OpenPage) -> Result<Box<dyn Page>, EngineError> {
        let OpenPage { tab, owner, .. } = request;
        let (tx, rx) = oneshot::channel();
        let agent = owner.agent.clone();
        let posted = post_to_ui(move || {
            let _ = tx.send(crate::chrome::take_human_tab(tab, &agent));
        });
        if !posted {
            return Err(EngineError::Unsupported {
                engine: EngineKind::Cef,
                what: "cef runtime not running".to_owned(),
            });
        }
        let browser = rx.await.ok().flatten().ok_or_else(|| {
            EngineError::Refused(
                "that tab is not one of the human's free tabs. See tandem.listHumanTabs".to_owned(),
            )
        })?;
        tracing::info!(%tab, "agent took a human tab");
        Ok(Box::new(ChromeAgentPage {
            tab,
            page: AgentPage::taken(browser, owner),
            taken: true,
        }))
    }
}

/// An agent's page in a chrome tab. When dropped, closes a tab the agent opened, and
/// gives a taken tab back to the human.
struct ChromeAgentPage {
    tab: TabId,
    page: AgentPage,
    taken: bool,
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

    async fn evaluate(&mut self, script: Evaluate) -> Result<serde_json::Value, EngineError> {
        self.page.evaluate(script).await
    }
}

impl Drop for ChromeAgentPage {
    fn drop(&mut self) {
        let tab = self.tab;
        // The tab may be gone already, if the human closed it.
        if self.taken {
            post_to_ui(move || crate::chrome::give_back(tab));
        } else {
            post_to_ui(move || crate::chrome::close_agent_tab(tab));
        }
    }
}
