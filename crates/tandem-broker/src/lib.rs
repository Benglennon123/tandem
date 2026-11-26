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
//!   [`TabId`] and session stay the same. [`Broker::click`] and [`Broker::type_text`] do
//!   this on their own when the light engine returns `Unsupported`, then retry once.
//! - **Page prompts.** When a page an agent drives opens a JavaScript dialog or a
//!   permission prompt, the engine reports it through the tab's [`PageOwner`]. The tab
//!   moves to `AwaitingHuman` until the human answers, then goes back to the agent.
//! - **Logging.** Every accepted action is appended to the per-agent [`ActionLog`].
//!
//! Engines plug in through [`tandem_engine::EngineBackend`].

mod error;
mod log;
mod tab;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tandem_core::{Action, AgentId, AxTree, Control, EngineKind, SessionId, TabId};
use tandem_engine::{Attention, AttentionHook, EngineBackend, EngineError, Page, PageOwner};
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

    /// Names an agent, as its MCP client introduced itself. Shown on page prompts.
    pub fn set_agent_name(&self, agent: AgentId, name: impl Into<String>) {
        let name = name.into();
        if name.trim().is_empty() {
            return;
        }
        self.names
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(agent, name);
    }

    /// The agent's name, or a plain stand-in if it never gave one.
    #[must_use]
    pub fn agent_name(&self, agent: AgentId) -> String {
        self.names
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&agent)
            .cloned()
            .unwrap_or_else(|| "An agent".to_owned())
    }

    /// The owner handed to a tab's page: the agent's name, and a hook that pauses the
    /// agent while the page waits on the human.
    fn page_owner(&self, agent: AgentId, tab: TabId) -> PageOwner {
        let state = Arc::downgrade(&self.state);
        let attention: AttentionHook = Arc::new(move |attention| {
            if let Some(state) = state.upgrade() {
                page_attention(&state, tab, attention);
            }
        });
        PageOwner {
            agent: self.agent_name(agent),
            attention,
        }
    }

    /// The page shows a prompt only the human may answer. If the agent has control,
    /// the tab moves to `AwaitingHuman` with `reason` until [`Broker::page_resolved`].
    ///
    /// Engines report this through the tab's [`PageOwner`]. It is public for tests and
    /// for shells that see prompts themselves.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`].
    pub fn page_needs_human(
        &self,
        tab: TabId,
        reason: impl Into<String>,
    ) -> Result<(), BrokerError> {
        if !self.state().tabs.contains_key(&tab) {
            return Err(BrokerError::UnknownTab(tab));
        }
        page_attention(
            &self.state,
            tab,
            Attention::Needed {
                reason: reason.into(),
            },
        );
        Ok(())
    }

    /// The human answered a page prompt. Once none are left, a tab the page paused goes
    /// back to the agent. A tab the human took over, or handed back, is left alone.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`].
    pub fn page_resolved(&self, tab: TabId) -> Result<(), BrokerError> {
        if !self.state().tabs.contains_key(&tab) {
            return Err(BrokerError::UnknownTab(tab));
        }
        page_attention(&self.state, tab, Attention::Resolved);
        Ok(())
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
        self.state()
            .tabs
            .insert(tab, TabEntry::new(agent, self.default_session, engine));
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
    /// The URL is remembered as the tab's last URL even if loading fails, so a later
    /// escalation reloads it in the heavier engine.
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
        self.set_url(tab, Some(url.clone()));
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        page.navigate(&url).await?;
        self.set_url(tab, page.url().cloned());
        Ok(())
    }

    /// Clicks the node with this accessibility reference.
    ///
    /// If the light engine cannot do it, the tab is escalated to CEF and the click is
    /// retried once there. Returns the engine that performed the click.
    ///
    /// # Errors
    /// Authorization errors, [`BrokerError::CannotEscalate`] if escalation is needed but
    /// no CEF engine is registered, or an engine error.
    pub async fn click(
        &self,
        agent: AgentId,
        tab: TabId,
        node_ref: u64,
    ) -> Result<EngineKind, BrokerError> {
        self.act(agent, tab, Action::Click { node_ref }).await
    }

    /// Types text into the node with this accessibility reference.
    ///
    /// Escalates and retries once like [`Broker::click`]. Returns the engine that typed.
    ///
    /// # Errors
    /// Same as [`Broker::click`].
    pub async fn type_text(
        &self,
        agent: AgentId,
        tab: TabId,
        node_ref: u64,
        text: impl Into<String>,
    ) -> Result<EngineKind, BrokerError> {
        let text = text.into();
        self.act(agent, tab, Action::Type { node_ref, text }).await
    }

    /// Authorizes, logs and runs a page action, escalating from the light engine to CEF
    /// and retrying once if the light engine refuses.
    async fn act(
        &self,
        agent: AgentId,
        tab: TabId,
        action: Action,
    ) -> Result<EngineKind, BrokerError> {
        self.record(agent, tab, action.clone())?;
        let cause = match self.dispatch(tab, &action).await {
            Ok(engine) => return Ok(engine),
            Err(BrokerError::Engine(e))
                if e.should_escalate() && self.engine_of(tab) == Some(EngineKind::Lite) =>
            {
                e
            }
            Err(e) => return Err(e),
        };
        if !self.backends.contains_key(&EngineKind::Cef) {
            tracing::warn!(%agent, %tab, error = %cause, "escalation needed but no cef engine");
            return Err(BrokerError::CannotEscalate {
                tab,
                source: Box::new(cause),
            });
        }
        tracing::info!(%agent, %tab, error = %cause, "light engine refused, escalating");
        self.escalate(agent, tab, EngineKind::Cef).await?;
        // Escalation reloads the page, which takes time. The human may have taken over.
        self.authorize(agent, tab)?;
        self.dispatch(tab, &action).await
    }

    /// Runs a click or type on the tab's current page. Returns the engine that ran it.
    async fn dispatch(&self, tab: TabId, action: &Action) -> Result<EngineKind, BrokerError> {
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        match action {
            Action::Click { node_ref } => page.click(*node_ref).await?,
            Action::Type { node_ref, text } => page.type_text(*node_ref, text).await?,
            other => {
                return Err(BrokerError::Engine(EngineError::Unsupported {
                    engine: self.engine_of(tab).unwrap_or(EngineKind::Lite),
                    what: format!("dispatch of {other:?}"),
                }));
            }
        }
        // A click may have navigated. Keep the last URL current for escalation.
        if let Some(url) = page.url() {
            self.set_url(tab, Some(url.clone()));
        }
        self.engine_of(tab).ok_or(BrokerError::UnknownTab(tab))
    }

    fn engine_of(&self, tab: TabId) -> Option<EngineKind> {
        self.state().tabs.get(&tab).map(|t| t.engine)
    }

    fn set_url(&self, tab: TabId, url: Option<url::Url>) {
        if let (Some(entry), Some(url)) = (self.state().tabs.get_mut(&tab), url) {
            entry.url = Some(url);
        }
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

    /// The owning agent takes control back after asking for the human.
    ///
    /// Use this when the human finished but has no way to hand back, for example in the
    /// headless daemon, or when the agent no longer needs help. It only undoes the agent's
    /// own [`Broker::request_human`]. A tab the human took over stays paused until the
    /// human calls [`Broker::hand_back`]. Calling it while the agent already has control
    /// does nothing.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`], [`BrokerError::NotOwner`], or [`BrokerError::Paused`]
    /// if the human took over.
    pub fn agent_hand_back(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        let mut state = self.state();
        let entry = state
            .tabs
            .get_mut(&tab)
            .ok_or(BrokerError::UnknownTab(tab))?;
        entry.check_owner(agent, tab)?;
        match entry.control {
            Control::Agent => return Ok(()),
            Control::Human => return Err(BrokerError::Paused { tab }),
            Control::AwaitingHuman { .. } => entry.control = Control::Agent,
        }
        drop(state);
        self.log.append(agent, tab, Action::HandBack);
        tracing::info!(%agent, %tab, "agent took control back");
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

    /// Moves a tab to another engine, keeping its ID and session.
    ///
    /// The new page opens on the tab's session, so cookies carry over, and reloads the
    /// tab's last URL. Then it replaces the old page behind the same [`TabId`]. Page state
    /// outside cookies and storage is lost. If the tab already runs in `to`, nothing
    /// happens. If opening or loading the new page fails, the tab stays where it was.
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
        let (session, engine, last_url, old_page) = {
            let state = self.state();
            let entry = state.tabs.get(&tab).ok_or(BrokerError::UnknownTab(tab))?;
            (
                entry.session,
                entry.engine,
                entry.url.clone(),
                state.pages.get(&tab).cloned(),
            )
        };
        if engine == to {
            return Ok(());
        }
        let backend = self.backends.get(&to).ok_or(BrokerError::NoBackend(to))?;
        let url = match (last_url, old_page) {
            (Some(url), _) => Some(url),
            (None, Some(p)) => p.lock().await.url().cloned(),
            (None, None) => None,
        };
        let mut page = backend.open_page(session).await?;
        page.set_owner(self.page_owner(agent, tab));
        if let Some(url) = &url {
            page.navigate(url).await?;
        }
        let mut state = self.state();
        if let Some(entry) = state.tabs.get_mut(&tab) {
            entry.engine = to;
        }
        state.pages.insert(tab, Arc::new(AsyncMutex::new(page)));
        drop(state);
        self.log.append(agent, tab, Action::Escalate { to });
        tracing::info!(%agent, %tab, from = ?engine, ?to, "tab escalated");
        Ok(())
    }
}

fn lock_state(state: &Mutex<State>) -> MutexGuard<'_, State> {
    // State updates are single assignments, so a poisoned lock still holds valid data.
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Applies a page's [`Attention`] report to its tab. See [`Broker::page_needs_human`].
fn page_attention(state: &Mutex<State>, tab: TabId, attention: Attention) {
    let mut state = lock_state(state);
    let Some(entry) = state.tabs.get_mut(&tab) else {
        return;
    };
    match attention {
        Attention::Needed { reason } => {
            entry.page_holds += 1;
            if entry.control == Control::Agent {
                entry.control = Control::AwaitingHuman {
                    reason: reason.clone(),
                };
                entry.paused_by_page = true;
                tracing::info!(%tab, owner = %entry.owner, %reason, "page needs the human");
            }
        }
        Attention::Resolved => {
            entry.page_holds = entry.page_holds.saturating_sub(1);
            if entry.page_holds > 0 || !entry.paused_by_page {
                return;
            }
            entry.paused_by_page = false;
            if matches!(entry.control, Control::AwaitingHuman { .. }) {
                entry.control = Control::Agent;
                tracing::info!(%tab, owner = %entry.owner, "page prompt answered, back to agent");
            }
        }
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

    /// Fake engines. Each page call is recorded as "<engine>:<call>" in a shared list.
    mod fake {
        use std::sync::{Arc, Mutex};

        use async_trait::async_trait;
        use tandem_core::{AxNode, AxTree, EngineKind, SessionId};
        use tandem_engine::{Attention, EngineBackend, EngineError, Page, PageOwner};
        use url::Url;

        pub(super) type Calls = Arc<Mutex<Vec<String>>>;

        pub(super) struct Backend {
            pub(super) kind: EngineKind,
            /// Click and type return `Unsupported` when set.
            pub(super) refuse_actions: bool,
            pub(super) calls: Calls,
        }

        #[async_trait]
        impl EngineBackend for Backend {
            fn kind(&self) -> EngineKind {
                self.kind
            }

            async fn open_page(&self, session: SessionId) -> Result<Box<dyn Page>, EngineError> {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("{:?}:open {session}", self.kind));
                Ok(Box::new(FakePage {
                    kind: self.kind,
                    refuse_actions: self.refuse_actions,
                    calls: Arc::clone(&self.calls),
                    url: None,
                }))
            }
        }

        struct FakePage {
            kind: EngineKind,
            refuse_actions: bool,
            calls: Calls,
            url: Option<Url>,
        }

        impl FakePage {
            fn call(&self, what: String) -> Result<(), EngineError> {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("{:?}:{what}", self.kind));
                if self.refuse_actions {
                    return Err(EngineError::Unsupported {
                        engine: self.kind,
                        what,
                    });
                }
                Ok(())
            }
        }

        #[async_trait]
        impl Page for FakePage {
            async fn navigate(&mut self, url: &Url) -> Result<(), EngineError> {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("{:?}:navigate {url}", self.kind));
                self.url = Some(url.clone());
                Ok(())
            }

            fn url(&self) -> Option<&Url> {
                self.url.as_ref()
            }

            async fn accessibility_tree(&self) -> Result<AxTree, EngineError> {
                Ok(AxTree {
                    root: AxNode::new(0, "document"),
                })
            }

            async fn click(&mut self, node_ref: u64) -> Result<(), EngineError> {
                self.call(format!("click {node_ref}"))
            }

            async fn type_text(&mut self, node_ref: u64, text: &str) -> Result<(), EngineError> {
                self.call(format!("type {node_ref} {text}"))
            }

            fn set_owner(&mut self, owner: PageOwner) {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("{:?}:owner {}", self.kind, owner.agent));
                // Prompts in these tests come through the hook, as an engine sends them.
                if owner.agent == "prompt-on-open" {
                    (owner.attention)(Attention::Needed {
                        reason: "example.com says hi".to_owned(),
                    });
                }
            }
        }
    }

    /// A broker with a fake light engine and, optionally, a fake CEF engine.
    fn fake_broker(lite_refuses: bool, cef: Option<bool>) -> (Broker, fake::Calls) {
        let calls = fake::Calls::default();
        let mut b =
            Broker::new(Arc::new(SessionStore::new())).with_backend(Arc::new(fake::Backend {
                kind: EngineKind::Lite,
                refuse_actions: lite_refuses,
                calls: Arc::clone(&calls),
            }));
        if let Some(refuse_actions) = cef {
            b = b.with_backend(Arc::new(fake::Backend {
                kind: EngineKind::Cef,
                refuse_actions,
                calls: Arc::clone(&calls),
            }));
        }
        (b, calls)
    }

    fn page_calls(calls: &fake::Calls) -> Vec<String> {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| !c.contains(":open ") && !c.contains(":owner "))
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

    fn url(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    #[tokio::test]
    async fn click_and_type_run_on_the_page_and_are_logged() {
        let (b, calls) = fake_broker(false, None);
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

        assert_eq!(b.click(agent, tab, 7).await.unwrap(), EngineKind::Lite);
        assert_eq!(
            b.type_text(agent, tab, 8, "hi").await.unwrap(),
            EngineKind::Lite
        );

        assert_eq!(page_calls(&calls), ["Lite:click 7", "Lite:type 8 hi"]);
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
        let (b, calls) = fake_broker(false, None);
        let (alice, bob) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(alice, EngineKind::Lite).await.unwrap();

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
        let (b, calls) = fake_broker(false, None);
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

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
        assert_eq!(page_calls(&calls), ["Lite:click 1"]);
    }

    #[tokio::test]
    async fn agent_hand_back_undoes_only_its_own_request() {
        let (b, _) = fake_broker(false, None);
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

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
    async fn unsupported_action_escalates_to_cef_and_retries_once() {
        let (b, calls) = fake_broker(true, Some(false));
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();
        b.navigate(agent, tab, url("https://example.com/login"))
            .await
            .unwrap();

        assert_eq!(
            b.type_text(agent, tab, 3, "me").await.unwrap(),
            EngineKind::Cef
        );

        assert_eq!(
            page_calls(&calls),
            [
                "Lite:navigate https://example.com/login",
                "Lite:type 3 me",
                "Cef:navigate https://example.com/login",
                "Cef:type 3 me",
            ]
        );
        // Both pages opened on the same session.
        let opens: Vec<String> = calls
            .lock()
            .unwrap()
            .iter()
            .filter_map(|c| c.split_once(":open ").map(|(_, s)| s.to_owned()))
            .collect();
        assert_eq!(opens.len(), 2);
        assert_eq!(opens[0], opens[1]);

        let info = &b.tabs(agent)[0];
        assert_eq!(info.id, tab);
        assert_eq!(info.engine, EngineKind::Cef);
        assert_eq!(info.url, Some(url("https://example.com/login")));
        assert_eq!(
            logged(&b, agent),
            [
                Action::Navigate {
                    url: url("https://example.com/login")
                },
                Action::Type {
                    node_ref: 3,
                    text: "me".into()
                },
                Action::Escalate {
                    to: EngineKind::Cef
                },
            ]
        );

        // Later actions go straight to CEF.
        b.click(agent, tab, 4).await.unwrap();
        assert_eq!(page_calls(&calls).last().unwrap(), "Cef:click 4");
    }

    #[tokio::test]
    async fn retry_after_escalation_happens_only_once() {
        let (b, calls) = fake_broker(true, Some(true));
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

        let err = b.click(agent, tab, 5).await.unwrap_err();
        assert!(matches!(
            err,
            BrokerError::Engine(EngineError::Unsupported {
                engine: EngineKind::Cef,
                ..
            })
        ));
        assert_eq!(page_calls(&calls), ["Lite:click 5", "Cef:click 5"]);
        assert_eq!(b.tabs(agent)[0].engine, EngineKind::Cef);
    }

    #[tokio::test]
    async fn unsupported_action_without_cef_is_a_clear_error() {
        let (b, calls) = fake_broker(true, None);
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

        let err = b.click(agent, tab, 5).await.unwrap_err();
        assert!(matches!(err, BrokerError::CannotEscalate { .. }), "{err}");
        assert!(err.to_string().contains("no CEF engine is registered"));
        assert_eq!(page_calls(&calls), ["Lite:click 5"]);
        assert_eq!(b.tabs(agent)[0].engine, EngineKind::Lite);
        assert_eq!(logged(&b, agent), [Action::Click { node_ref: 5 }]);
    }

    #[tokio::test]
    async fn manual_escalate_checks_control_and_is_idempotent() {
        let (b, calls) = fake_broker(false, Some(false));
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

        assert!(matches!(
            b.escalate(other, tab, EngineKind::Cef).await,
            Err(BrokerError::NotOwner { .. })
        ));
        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.escalate(agent, tab, EngineKind::Cef).await,
            Err(BrokerError::Paused { .. })
        ));
        b.hand_back(tab).unwrap();

        b.escalate(agent, tab, EngineKind::Cef).await.unwrap();
        b.escalate(agent, tab, EngineKind::Cef).await.unwrap();
        // A blank tab has no URL to reload.
        assert!(page_calls(&calls).is_empty());
        assert_eq!(b.tabs(agent)[0].engine, EngineKind::Cef);
        assert_eq!(
            logged(&b, agent),
            [Action::Escalate {
                to: EngineKind::Cef
            }]
        );
    }

    #[tokio::test]
    async fn pages_learn_their_agent_name() {
        let (b, calls) = fake_broker(false, None);
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude-code");
        b.open_tab(agent, EngineKind::Lite).await.unwrap();
        let other = AgentId::new();
        b.open_tab(other, EngineKind::Lite).await.unwrap();
        let owners: Vec<String> = calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.contains(":owner "))
            .cloned()
            .collect();
        assert_eq!(owners, ["Lite:owner claude-code", "Lite:owner An agent"]);
    }

    #[tokio::test]
    async fn a_page_prompt_pauses_the_agent_until_answered() {
        let (b, _) = fake_broker(false, None);
        let agent = AgentId::new();
        b.set_agent_name(agent, "prompt-on-open");
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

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
        let (b, _) = fake_broker(false, None);
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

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
        let (b, _) = fake_broker(false, None);
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Lite).await.unwrap();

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
