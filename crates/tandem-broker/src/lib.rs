//! The broker: the single owner of tab state.
//!
//! Agents and the human never touch engines directly. Every request goes through the
//! broker, which enforces:
//! - **Ownership.** Each tab belongs to one agent. That agent's tabs are its workspace.
//!   Other agents get [`BrokerError::NotOwner`].
//! - **Handoff.** An agent calls [`Broker::request_human`]. The tab pauses until the human
//!   calls [`Broker::hand_back`].
//! - **Takeover.** The shell calls [`Broker::human_takeover`] when the human clicks into an
//!   agent tab. The agent is paused the same way.
//! - **Escalation.** [`Broker::escalate`] moves a tab from the light engine to CEF. The
//!   [`TabId`] and session stay the same.
//! - **Logging.** Every accepted action is appended to the per-agent [`ActionLog`].
//!
//! Engines plug in through [`tandem_engine::EngineBackend`].

mod error;
mod log;
mod tab;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tandem_core::{Action, AgentId, AxTree, Control, EngineKind, SessionId, TabId};
use tandem_engine::{EngineBackend, Page};
use tandem_session::SessionStore;
use tokio::sync::Mutex as AsyncMutex;

pub use error::BrokerError;
pub use log::ActionLog;
pub use tab::TabInfo;

use tab::TabEntry;

type PageHandle = Arc<AsyncMutex<Box<dyn Page>>>;

#[derive(Default)]
struct State {
    tabs: HashMap<TabId, TabEntry>,
    pages: HashMap<TabId, PageHandle>,
}

/// The broker. Share it as `Arc<Broker>`.
pub struct Broker {
    state: Mutex<State>,
    backends: HashMap<EngineKind, Arc<dyn EngineBackend>>,
    sessions: Arc<SessionStore>,
    default_session: SessionId,
    log: ActionLog,
}

impl std::fmt::Debug for Broker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Broker")
            .field("backends", &self.backends.keys().collect::<Vec<_>>())
            .field("default_session", &self.default_session)
            .finish_non_exhaustive()
    }
}

impl Broker {
    /// Creates a broker with no engines. Add them with [`Broker::with_backend`].
    #[must_use]
    pub fn new(sessions: Arc<SessionStore>) -> Self {
        Self {
            state: Mutex::default(),
            backends: HashMap::new(),
            sessions,
            default_session: SessionId::new(),
            log: ActionLog::default(),
        }
    }

    /// Registers an engine. A later backend of the same kind replaces an earlier one.
    #[must_use]
    pub fn with_backend(mut self, backend: Arc<dyn EngineBackend>) -> Self {
        self.backends.insert(backend.kind(), backend);
        self
    }

    /// The shared session store.
    #[must_use]
    pub fn sessions(&self) -> &Arc<SessionStore> {
        &self.sessions
    }

    /// The action log.
    #[must_use]
    pub fn log(&self) -> &ActionLog {
        &self.log
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // State updates are single assignments, so a poisoned lock still holds valid data.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens a tab owned by `agent` in the given engine.
    ///
    /// All agents share one session by default, so a login done once is reused.
    ///
    /// # Errors
    /// [`BrokerError::NoBackend`] if the engine is not registered, or an engine error.
    pub async fn open_tab(&self, agent: AgentId, engine: EngineKind) -> Result<TabId, BrokerError> {
        let backend = self
            .backends
            .get(&engine)
            .ok_or(BrokerError::NoBackend(engine))?;
        let page = backend.open_page(self.default_session).await?;
        let tab = TabId::new();
        let mut state = self.state();
        state
            .tabs
            .insert(tab, TabEntry::new(agent, self.default_session, engine));
        state.pages.insert(tab, Arc::new(AsyncMutex::new(page)));
        tracing::info!(%agent, %tab, ?engine, "tab opened");
        Ok(tab)
    }

    /// Tabs in `agent`'s workspace.
    #[must_use]
    pub fn tabs(&self, agent: AgentId) -> Vec<TabInfo> {
        let state = self.state();
        let mut tabs: Vec<_> = state
            .tabs
            .iter()
            .filter(|(_, t)| t.owner == agent)
            .map(|(id, t)| t.info(*id))
            .collect();
        tabs.sort_by_key(|t| t.id);
        tabs
    }

    /// All tabs, for the human's view.
    #[must_use]
    pub fn all_tabs(&self) -> Vec<TabInfo> {
        let state = self.state();
        let mut tabs: Vec<_> = state.tabs.iter().map(|(id, t)| t.info(*id)).collect();
        tabs.sort_by_key(|t| t.id);
        tabs
    }

    /// Checks that `agent` owns `tab` and currently has control.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`], [`BrokerError::NotOwner`] or [`BrokerError::Paused`].
    pub fn authorize(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        let state = self.state();
        let entry = state.tabs.get(&tab).ok_or(BrokerError::UnknownTab(tab))?;
        entry.authorize(agent, tab)
    }

    /// Authorizes and logs an action. Call before dispatching it to the engine.
    ///
    /// # Errors
    /// Same as [`Broker::authorize`].
    pub fn record(&self, agent: AgentId, tab: TabId, action: Action) -> Result<(), BrokerError> {
        self.authorize(agent, tab)?;
        self.log.append(agent, tab, action);
        Ok(())
    }

    fn page(&self, tab: TabId) -> Result<PageHandle, BrokerError> {
        self.state()
            .pages
            .get(&tab)
            .cloned()
            .ok_or(BrokerError::UnknownTab(tab))
    }

    /// Returns the accessibility tree of a tab.
    ///
    /// # Errors
    /// Authorization errors, or an engine error.
    pub async fn snapshot(&self, agent: AgentId, tab: TabId) -> Result<AxTree, BrokerError> {
        self.record(agent, tab, Action::Snapshot)?;
        let page = self.page(tab)?;
        let page = page.lock().await;
        Ok(page.accessibility_tree().await?)
    }

    /// Navigates a tab.
    ///
    /// # Errors
    /// Authorization errors, or an engine error. An engine error with
    /// [`tandem_engine::EngineError::should_escalate`] set means the caller may escalate.
    pub async fn navigate(
        &self,
        agent: AgentId,
        tab: TabId,
        url: url::Url,
    ) -> Result<(), BrokerError> {
        self.record(agent, tab, Action::Navigate { url: url.clone() })?;
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        Ok(page.navigate(&url).await?)
    }

    /// The agent asks for the human. The tab pauses until [`Broker::hand_back`].
    ///
    /// # Errors
    /// Same as [`Broker::authorize`].
    pub fn request_human(
        &self,
        agent: AgentId,
        tab: TabId,
        reason: impl Into<String>,
    ) -> Result<(), BrokerError> {
        let reason = reason.into();
        let mut state = self.state();
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        entry.authorize(agent, tab)?;
        entry.control = Control::AwaitingHuman {
            reason: reason.clone(),
        };
        drop(state);
        self.log.append(
            agent,
            tab,
            Action::RequestHuman {
                reason: reason.clone(),
            },
        );
        tracing::info!(%agent, %tab, %reason, "human requested");
        Ok(())
    }

    /// The human clicked into a tab. The owning agent is paused.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`].
    pub fn human_takeover(&self, tab: TabId) -> Result<(), BrokerError> {
        let mut state = self.state();
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        entry.control = Control::Human;
        tracing::info!(%tab, owner = %entry.owner, "human took over");
        Ok(())
    }

    /// The human is done. Control returns to the owning agent.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`].
    pub fn hand_back(&self, tab: TabId) -> Result<(), BrokerError> {
        let mut state = self.state();
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        entry.control = Control::Agent;
        tracing::info!(%tab, owner = %entry.owner, "handed back to agent");
        Ok(())
    }

    /// Moves a tab to a heavier engine, keeping its ID and session.
    ///
    /// The new page reloads the current URL. Cookies carry over through the shared
    /// session store.
    ///
    /// # Errors
    /// Authorization errors, [`BrokerError::NoBackend`], or an engine error.
    pub async fn escalate(
        &self,
        agent: AgentId,
        tab: TabId,
        to: EngineKind,
    ) -> Result<(), BrokerError> {
        self.authorize(agent, tab)?;
        let backend = self.backends.get(&to).ok_or(BrokerError::NoBackend(to))?;
        let (session, old_page) = {
            let state = self.state();
            let entry = state.tabs.get(&tab).ok_or(BrokerError::UnknownTab(tab))?;
            (entry.session, state.pages.get(&tab).cloned())
        };
        let url = match old_page {
            Some(p) => p.lock().await.url().cloned(),
            None => None,
        };
        let mut page = backend.open_page(session).await?;
        if let Some(url) = &url {
            page.navigate(url).await?;
        }
        let mut state = self.state();
        if let Some(entry) = state.tabs.get_mut(&tab) {
            entry.engine = to;
        }
        state.pages.insert(tab, Arc::new(AsyncMutex::new(page)));
        tracing::info!(%agent, %tab, ?to, "tab escalated");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tandem_engine_lite::LiteEngine;

    use super::*;

    fn broker() -> Broker {
        let sessions = Arc::new(SessionStore::new());
        Broker::new(Arc::clone(&sessions)).with_backend(Arc::new(LiteEngine::new(sessions)))
    }

    #[tokio::test]
    async fn agents_only_see_and_drive_their_own_tabs() {
        let b = broker();
        let (alice, bob) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(alice, EngineKind::Lite).await.unwrap();

        assert_eq!(b.tabs(alice).len(), 1);
        assert!(b.tabs(bob).is_empty());
        assert!(b.authorize(alice, tab).is_ok());
        assert!(matches!(
            b.authorize(bob, tab),
            Err(BrokerError::NotOwner { .. })
        ));
    }

    #[tokio::test]
    async fn request_human_pauses_until_hand_back() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

        b.request_human(agent, tab, "captcha").unwrap();
        assert!(matches!(
            b.snapshot(agent, tab).await,
            Err(BrokerError::Paused { .. })
        ));

        b.hand_back(tab).unwrap();
        assert!(b.snapshot(agent, tab).await.is_ok());
    }

    #[tokio::test]
    async fn takeover_pauses_agent() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.authorize(agent, tab),
            Err(BrokerError::Paused { .. })
        ));
        assert_eq!(b.all_tabs()[0].control, Control::Human);
    }

    #[tokio::test]
    async fn accepted_actions_are_logged_per_agent() {
        let b = broker();
        let (alice, bob) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(alice, EngineKind::Lite).await.unwrap();

        b.snapshot(alice, tab).await.unwrap();
        let _ = b.snapshot(bob, tab).await;

        assert_eq!(b.log().for_agent(alice).len(), 1);
        assert!(b.log().for_agent(bob).is_empty());
    }

    #[tokio::test]
    async fn missing_backend_is_an_error() {
        let b = broker();
        let err = b
            .open_tab(AgentId::new(), EngineKind::Cef)
            .await
            .unwrap_err();
        assert!(matches!(err, BrokerError::NoBackend(EngineKind::Cef)));
    }
}
