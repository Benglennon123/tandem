//! The broker's engine: agent tabs open in the chrome.
//!
//! An agent's `tandem.openTab()` becomes a tab in the agent group of the normal window the
//! human used last, under the broker's tab ID, so takeover and hand back reach the
//! right tab. Its page loads at once, shown or not, and the agent drives it through
//! [`AgentPage`]. Opening a tab never takes focus. `tandem.closeTab` closes the tab.
//! Dropping the page, as when the agent disconnects, leaves it open and hands it to
//! the human, with its trail and replay.
//!
//! An agent may also take one of the human's tabs in a normal window. It stays where
//! it is, with its page and logins as they are, and dropping the page gives it back.
//!
//! Agent tabs and the human's tabs share the profile's request context, so they share
//! cookies, storage and logins. A login done in either is seen by both.

use async_trait::async_trait;
use tandem_core::{
    Action, ActionResult, Evaluate, HumanTab, Screenshot, ScreenshotOptions, Snapshot,
    SnapshotOptions, TabId,
};
use tandem_engine::{EngineBackend, EngineError, OpenPage, Page};
use tandem_engine_cef::agent::AgentPage;
use tandem_engine_cef::embed::post_to_ui;
use tokio::sync::oneshot;

/// Why an agent cannot take a tab that is not on offer.
const NOT_FREE: &str = "that tab is not one of the human's free tabs. See tandem.listHumanTabs";

/// Why an agent cannot take a streaming site's tab.
const IN_WEBKIT: &str = "that tab runs in WebKit to play protected media, and agents cannot drive it. \
    Open the site in a tab of your own to read it. Its media will not play there";

/// Opens agent tabs in the chrome.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct AgentTabs;

#[async_trait]
impl EngineBackend for AgentTabs {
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
                what: "cef runtime not running".to_owned(),
            });
        }
        let browser = rx.await.ok().flatten().ok_or(EngineError::Closed)?;
        tracing::info!(%tab, "agent tab opened in the chrome");
        Ok(Box::new(ChromeAgentPage {
            page: AgentPage::new(browser, owner),
            _let_go: LetGo { tab, taken: false },
        }))
    }

    fn close_page(&self, tab: TabId) -> Result<(), EngineError> {
        if post_to_ui(move || crate::chrome::close_agent_tab(tab)) {
            Ok(())
        } else {
            Err(EngineError::Unsupported {
                what: "cef runtime not running".to_owned(),
            })
        }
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
            if crate::chrome::webkit_tabs::opens_there(tab) {
                let _ = tx.send(Err(IN_WEBKIT));
                return;
            }
            let taken = crate::chrome::take_human_tab(tab, &agent);
            if taken.is_some() {
                crate::passwords::withdraw(tab);
            }
            let _ = tx.send(taken.ok_or(NOT_FREE));
        });
        if !posted {
            return Err(EngineError::Unsupported {
                what: "cef runtime not running".to_owned(),
            });
        }
        let browser = rx
            .await
            .unwrap_or(Err(NOT_FREE))
            .map_err(|why| EngineError::Refused(why.to_owned()))?;
        tracing::info!(%tab, "agent took a human tab");
        Ok(Box::new(ChromeAgentPage {
            page: AgentPage::new(browser, owner),
            _let_go: LetGo { tab, taken: true },
        }))
    }
}

/// An agent's page in a chrome tab. When dropped, hands a tab the agent opened to the
/// human, still open, and gives a taken tab back.
///
/// Fields drop in order. The engine lets go of the page before the chrome offers the tab
/// again: the other way round, another agent could take it and then lose its name on the
/// page, which would turn the password manager on in a tab it drives.
struct ChromeAgentPage {
    page: AgentPage,
    _let_go: LetGo,
}

/// Tells the chrome, when dropped, that the agent let go of `tab`.
struct LetGo {
    tab: TabId,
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

    async fn read(&mut self, script: Evaluate) -> Result<Option<serde_json::Value>, EngineError> {
        self.page.read(script).await
    }

    async fn clear_secrets(&mut self) -> Result<(), EngineError> {
        self.page.clear_secrets().await
    }

    async fn shed_scripts(&mut self) -> Result<(), EngineError> {
        self.page.shed_scripts().await
    }

    async fn frame(&mut self) -> Result<tandem_core::trail::Frame, EngineError> {
        self.page.frame().await
    }

    async fn dev_log(
        &mut self,
        query: tandem_core::DevLogQuery,
    ) -> Result<tandem_core::DevLog, EngineError> {
        self.page.dev_log(query).await
    }

    async fn preview_tailor(
        &mut self,
        tailor: Option<tandem_core::ActiveTailor>,
    ) -> Result<Vec<String>, EngineError> {
        self.page.preview_tailor(tailor).await
    }
}

impl Drop for LetGo {
    fn drop(&mut self) {
        let tab = self.tab;
        // The tab may be gone already, if the human or the agent closed it.
        if self.taken {
            post_to_ui(move || crate::chrome::give_back(tab));
        } else {
            post_to_ui(move || crate::chrome::agent_done(tab));
        }
    }
}
