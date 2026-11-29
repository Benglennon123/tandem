//! The broker's engine: agent tabs open in the chrome.
//!
//! An agent's `open_tab` becomes a tab in the agent group of the normal window the
//! human used last, under the broker's tab ID, so takeover and hand back reach the
//! right tab. Its page loads at once, shown or not, and the agent drives it through
//! [`AgentPage`]. Opening a tab never takes focus.

use async_trait::async_trait;
use tandem_core::EngineKind;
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
        Ok(Box::new(AgentPage::new(browser, owner)))
    }
}
