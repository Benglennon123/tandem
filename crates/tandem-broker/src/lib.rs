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
//! - **Page prompts.** When a page an agent drives opens a JavaScript dialog or a
//!   permission prompt, the engine reports it through the tab's [`PageOwner`]. The tab
//!   moves to `AwaitingHuman` until the human answers, then goes back to the agent.
//! - **Logging.** Every accepted action is appended to the per-agent [`ActionLog`].
//!
//! Engines plug in through [`tandem_engine::EngineBackend`].

mod calls;
mod control;
mod error;
mod log;
mod page_prompts;
mod tab;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tandem_core::{Action, AgentId, AxTree, EngineKind, SessionId, TabId};
use tandem_engine::{EngineBackend, EngineError, Page};
use tandem_session::SessionStore;
use tokio::sync::Mutex as AsyncMutex;

pub use calls::ToolCall;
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
    state: Arc<Mutex<State>>,
    names: Mutex<HashMap<AgentId, String>>,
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
            state: Arc::default(),
            names: Mutex::default(),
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
        lock_state(&self.state)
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
        let mut page = backend.open_page(self.default_session).await?;
        let tab = TabId::new();
        // Register the tab first, so a prompt the page raises at once finds it.
        self.state().tabs.insert(tab, TabEntry::new(agent, engine));
        page.set_owner(self.page_owner(agent, tab));
        self.state()
            .pages
            .insert(tab, Arc::new(AsyncMutex::new(page)));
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
    /// The URL is remembered as the tab's last URL even if loading fails, so the tab
    /// list shows where the agent was headed.
    ///
    /// # Errors
    /// Authorization errors, or an engine error.
    pub async fn navigate(
        &self,
        agent: AgentId,
        tab: TabId,
        url: url::Url,
    ) -> Result<(), BrokerError> {
        self.record(agent, tab, Action::Navigate { url: url.clone() })?;
        self.set_url(tab, Some(url.clone()));
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        page.navigate(&url).await?;
        self.set_url(tab, page.url().cloned());
        Ok(())
    }

    /// Clicks the node with this accessibility reference.
    ///
    /// # Errors
    /// Authorization errors, or an engine error.
    pub async fn click(
        &self,
        agent: AgentId,
        tab: TabId,
        node_ref: u64,
    ) -> Result<(), BrokerError> {
        self.act(agent, tab, Action::Click { node_ref }).await
    }

    /// Types text into the node with this accessibility reference.
    ///
    /// # Errors
    /// Same as [`Broker::click`].
    pub async fn type_text(
        &self,
        agent: AgentId,
        tab: TabId,
        node_ref: u64,
        text: impl Into<String>,
    ) -> Result<(), BrokerError> {
        let text = text.into();
        self.act(agent, tab, Action::Type { node_ref, text }).await
    }

    /// Authorizes, logs and runs a click or type on the tab's page.
    async fn act(&self, agent: AgentId, tab: TabId, action: Action) -> Result<(), BrokerError> {
        self.record(agent, tab, action.clone())?;
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        match &action {
            Action::Click { node_ref } => page.click(*node_ref).await?,
            Action::Type { node_ref, text } => page.type_text(*node_ref, text).await?,
            other => {
                return Err(BrokerError::Engine(EngineError::Unsupported {
                    engine: self.engine_of(tab).ok_or(BrokerError::UnknownTab(tab))?,
                    what: format!("dispatch of {other:?}"),
                }));
            }
        }
        // A click may have navigated. Keep the last URL current.
        if let Some(url) = page.url() {
            self.set_url(tab, Some(url.clone()));
        }
        Ok(())
    }

    fn engine_of(&self, tab: TabId) -> Option<EngineKind> {
        self.state().tabs.get(&tab).map(|t| t.engine)
    }

    fn set_url(&self, tab: TabId, url: Option<url::Url>) {
        if let (Some(entry), Some(url)) = (self.state().tabs.get_mut(&tab), url) {
            entry.url = Some(url);
        }
    }
}

pub(crate) fn lock_state(state: &Mutex<State>) -> MutexGuard<'_, State> {
    // State updates are single assignments, so a poisoned lock still holds valid data.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use tandem_core::Control;
    use tandem_engine::fake::{Calls, FakeEngine};

    use super::*;

    fn broker() -> Broker {
        fake_broker(FakeEngine::new()).0
    }

    fn fake_broker(engine: FakeEngine) -> (Broker, Calls) {
        let calls = engine.calls();
        let b = Broker::new(Arc::new(SessionStore::new())).with_backend(Arc::new(engine));
        (b, calls)
    }

    fn page_calls(calls: &Calls) -> Vec<String> {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| !c.starts_with("open ") && !c.starts_with("owner "))
            .cloned()
            .collect()
    }

    fn logged(b: &Broker, agent: AgentId) -> Vec<Action> {
        b.log()
            .for_agent(agent)
            .into_iter()
            .map(|r| r.action)
            .collect()
    }

    #[tokio::test]
    async fn agents_only_see_and_drive_their_own_tabs() {
        let b = broker();
        let (alice, bob) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(alice, EngineKind::Cef).await.unwrap();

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
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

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
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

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
        let tab = b.open_tab(alice, EngineKind::Cef).await.unwrap();

        b.snapshot(alice, tab).await.unwrap();
        let _ = b.snapshot(bob, tab).await;

        assert_eq!(b.log().for_agent(alice).len(), 1);
        assert!(b.log().for_agent(bob).is_empty());
    }

    #[tokio::test]
    async fn missing_backend_is_an_error() {
        let b = Broker::new(Arc::new(SessionStore::new()));
        let err = b
            .open_tab(AgentId::new(), EngineKind::Cef)
            .await
            .unwrap_err();
        assert!(matches!(err, BrokerError::NoBackend(EngineKind::Cef)));
    }

    #[tokio::test]
    async fn navigate_remembers_the_url() {
        let (b, calls) = fake_broker(FakeEngine::new());
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();
        let url = url::Url::parse("https://example.com/login").unwrap();

        b.navigate(agent, tab, url.clone()).await.unwrap();

        assert_eq!(page_calls(&calls), ["navigate https://example.com/login"]);
        assert_eq!(b.tabs(agent)[0].url, Some(url.clone()));
        assert_eq!(logged(&b, agent), [Action::Navigate { url }]);
    }

    #[tokio::test]
    async fn click_and_type_run_on_the_page_and_are_logged() {
        let (b, calls) = fake_broker(FakeEngine::new());
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        b.click(agent, tab, 7).await.unwrap();
        b.type_text(agent, tab, 8, "hi").await.unwrap();

        assert_eq!(page_calls(&calls), ["click 7", "type 8 hi"]);
        assert_eq!(
            logged(&b, agent),
            [
                Action::Click { node_ref: 7 },
                Action::Type {
                    node_ref: 8,
                    text: "hi".into()
                }
            ]
        );
    }

    #[tokio::test]
    async fn other_agents_cannot_click_or_type() {
        let (b, calls) = fake_broker(FakeEngine::new());
        let (alice, bob) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(alice, EngineKind::Cef).await.unwrap();

        assert!(matches!(
            b.click(bob, tab, 1).await,
            Err(BrokerError::NotOwner { .. })
        ));
        assert!(matches!(
            b.type_text(bob, tab, 1, "x").await,
            Err(BrokerError::NotOwner { .. })
        ));
        assert!(matches!(
            b.click(bob, TabId::new(), 1).await,
            Err(BrokerError::UnknownTab(_))
        ));
        assert!(page_calls(&calls).is_empty());
        assert!(logged(&b, bob).is_empty());
    }

    #[tokio::test]
    async fn paused_tabs_refuse_actions_until_handed_back() {
        let (b, calls) = fake_broker(FakeEngine::new());
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        b.request_human(agent, tab, "captcha").unwrap();
        assert!(matches!(
            b.click(agent, tab, 1).await,
            Err(BrokerError::Paused { .. })
        ));
        b.hand_back(tab).unwrap();

        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.type_text(agent, tab, 1, "x").await,
            Err(BrokerError::Paused { .. })
        ));
        assert!(page_calls(&calls).is_empty());

        b.hand_back(tab).unwrap();
        b.click(agent, tab, 1).await.unwrap();
        assert_eq!(page_calls(&calls), ["click 1"]);
    }

    #[tokio::test]
    async fn agent_hand_back_undoes_only_its_own_request() {
        let b = broker();
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        // No-op while the agent already has control.
        b.agent_hand_back(agent, tab).unwrap();
        assert!(logged(&b, agent).is_empty());

        b.request_human(agent, tab, "2fa").unwrap();
        assert!(matches!(
            b.agent_hand_back(other, tab),
            Err(BrokerError::NotOwner { .. })
        ));
        b.agent_hand_back(agent, tab).unwrap();
        assert_eq!(b.tabs(agent)[0].control, Control::Agent);

        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.agent_hand_back(agent, tab),
            Err(BrokerError::Paused { .. })
        ));
        assert_eq!(b.tabs(agent)[0].control, Control::Human);

        assert_eq!(
            logged(&b, agent),
            [
                Action::RequestHuman {
                    reason: "2fa".into()
                },
                Action::HandBack
            ]
        );
    }

    #[tokio::test]
    async fn pages_learn_their_agent_name() {
        let (b, calls) = fake_broker(FakeEngine::new());
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude-code");
        b.open_tab(agent, EngineKind::Cef).await.unwrap();
        let other = AgentId::new();
        b.open_tab(other, EngineKind::Cef).await.unwrap();
        let owners: Vec<String> = calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with("owner "))
            .cloned()
            .collect();
        assert_eq!(owners, ["owner claude-code", "owner An agent"]);
    }

    #[tokio::test]
    async fn a_page_prompt_pauses_the_agent_until_answered() {
        let (b, _) = fake_broker(FakeEngine::new().prompt_on_open("example.com says hi"));
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        assert_eq!(
            b.all_tabs()[0].control,
            Control::AwaitingHuman {
                reason: "example.com says hi".to_owned()
            }
        );
        assert!(matches!(
            b.authorize(agent, tab),
            Err(BrokerError::Paused { .. })
        ));

        b.page_resolved(tab).unwrap();
        assert!(b.authorize(agent, tab).is_ok());
    }

    #[tokio::test]
    async fn nested_prompts_resume_after_the_last() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        b.page_needs_human(tab, "a").unwrap();
        b.page_needs_human(tab, "b").unwrap();
        b.page_resolved(tab).unwrap();
        assert!(b.authorize(agent, tab).is_err());
        b.page_resolved(tab).unwrap();
        assert!(b.authorize(agent, tab).is_ok());
        // Extra reports do nothing.
        b.page_resolved(tab).unwrap();
        assert!(b.authorize(agent, tab).is_ok());
    }

    #[tokio::test]
    async fn a_page_never_hands_back_what_it_did_not_pause() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        // The agent asked for help first. The prompt keeps the agent's reason.
        b.request_human(agent, tab, "captcha").unwrap();
        b.page_needs_human(tab, "dialog").unwrap();
        b.page_resolved(tab).unwrap();
        assert_eq!(
            b.all_tabs()[0].control,
            Control::AwaitingHuman {
                reason: "captcha".to_owned()
            }
        );

        // The human takes over while a prompt is open. It stays theirs.
        b.hand_back(tab).unwrap();
        b.page_needs_human(tab, "dialog").unwrap();
        b.human_takeover(tab).unwrap();
        b.page_resolved(tab).unwrap();
        assert_eq!(b.all_tabs()[0].control, Control::Human);

        assert!(matches!(
            b.page_needs_human(TabId::new(), "x"),
            Err(BrokerError::UnknownTab(_))
        ));
    }
}
