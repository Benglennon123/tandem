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
//! - **One record of control.** Every change of who controls a tab, whoever made it,
//!   goes to the [`ControlHook`], so the chrome always shows what the broker enforces.
//! - **Taken tabs.** An agent may take one of the human's own tabs with
//!   [`Broker::take_tab`]. Letting go, or disconnecting, gives it back. It is never closed.
//! - **Page prompts.** When a page an agent drives opens a JavaScript dialog or a
//!   permission prompt, the engine reports it through the tab's [`PageOwner`]. The tab
//!   moves to `AwaitingHuman` until the human answers, then goes back to the agent.
//! - **Popups and downloads.** A page an agent tab opens becomes a tab of the same
//!   agent, with `opener` set. Agent downloads get an ID for [`Broker::read_download`].
//! - **Recipes.** With a [`tandem_recipes::RecipeStore`], the broker keeps the store and
//!   each agent's last proven code mode run, for `save_recipe`.
//! - **Logging.** Every accepted action is appended to the per-agent [`ActionLog`].
//!
//! Engines plug in through [`tandem_engine::EngineBackend`].

mod calls;
mod control;
mod download_text;
mod downloads;
mod error;
mod evaluate;
mod log;
mod page_prompts;
mod pages;
mod recipes;
mod screenshot;
mod tab;
mod taken;
#[cfg(test)]
mod test_engine;
mod upload;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tandem_core::{
    Action, ActionResult, AgentId, EngineKind, LogEntry, SessionId, Snapshot, SnapshotOptions,
    TabId,
};
use tandem_engine::{EngineBackend, OpenPage, Page};
use tandem_session::SessionStore;
use tokio::sync::Mutex as AsyncMutex;

pub use calls::ToolCall;
pub use control::ControlHook;
pub use download_text::{DownloadText, MAX_TEXT_BYTES};
pub use error::BrokerError;
pub use log::ActionLog;
pub use tab::TabInfo;
pub use upload::{UploadPolicy, UploadRefused};

use tab::TabEntry;

type PageHandle = Arc<AsyncMutex<Box<dyn Page>>>;

#[derive(Default)]
struct State {
    tabs: HashMap<TabId, TabEntry>,
    pages: HashMap<TabId, PageHandle>,
    downloads: downloads::Downloads,
    on_control: Option<ControlHook>,
}

/// The broker. Share it as `Arc<Broker>`.
pub struct Broker {
    state: Arc<Mutex<State>>,
    names: Mutex<HashMap<AgentId, String>>,
    backends: HashMap<EngineKind, Arc<dyn EngineBackend>>,
    sessions: Arc<SessionStore>,
    default_session: SessionId,
    log: ActionLog,
    uploads: UploadPolicy,
    recipes: Option<Arc<tandem_recipes::RecipeStore>>,
    proven: Mutex<HashMap<AgentId, tandem_recipes::Proven>>,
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
            uploads: UploadPolicy::default(),
            recipes: None,
            proven: Mutex::default(),
        }
    }

    /// Sets the folders `upload_file` may read from. None by default.
    #[must_use]
    pub fn with_uploads(mut self, uploads: UploadPolicy) -> Self {
        self.uploads = uploads;
        self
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
        let tab = TabId::new();
        // Register the tab first, so a prompt the page raises at once finds it.
        self.state().tabs.insert(tab, TabEntry::new(agent, engine));
        let request = OpenPage {
            tab,
            session: self.default_session,
            owner: self.page_owner(agent, tab),
        };
        let page = match backend.open_page(request).await {
            Ok(page) => page,
            Err(error) => {
                self.state().tabs.remove(&tab);
                return Err(error.into());
            }
        };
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

    /// Authorizes and logs an entry. Call before handing work to the engine.
    ///
    /// # Errors
    /// Same as [`Broker::authorize`].
    pub fn record(&self, agent: AgentId, tab: TabId, entry: LogEntry) -> Result<(), BrokerError> {
        self.authorize(agent, tab)?;
        self.log.append(agent, tab, entry);
        Ok(())
    }

    fn page(&self, tab: TabId) -> Result<PageHandle, BrokerError> {
        self.state()
            .pages
            .get(&tab)
            .cloned()
            .ok_or(BrokerError::UnknownTab(tab))
    }

    /// Reads a tab's page.
    ///
    /// # Errors
    /// Authorization errors, or an engine error.
    pub async fn snapshot(
        &self,
        agent: AgentId,
        tab: TabId,
        options: SnapshotOptions,
    ) -> Result<Snapshot, BrokerError> {
        self.record(agent, tab, LogEntry::Snapshot)?;
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        Ok(page.snapshot(options).await?)
    }

    /// Runs one action on a tab's page.
    ///
    /// A navigation's URL is remembered as the tab's last URL even if loading fails,
    /// so the tab list shows where the agent was headed.
    ///
    /// # Errors
    /// Authorization errors, or an engine error.
    pub async fn act(
        &self,
        agent: AgentId,
        tab: TabId,
        mut action: Action,
    ) -> Result<ActionResult, BrokerError> {
        self.record(agent, tab, LogEntry::Act(action.clone()))?;
        if let Action::Upload { paths, .. } = &mut action {
            // The page only ever sees files the policy resolved.
            *paths = self.uploads.check(paths)?;
        }
        if let Action::Navigate { url } = &action {
            self.set_url(tab, Some(url.clone()));
        }
        let page = self.page(tab)?;
        let mut page = page.lock().await;
        let mut result = page.act(action).await?;
        // A click may have navigated. Keep the last URL current, and name the tabs
        // and downloads the page started since the last result.
        if let Some(entry) = self.state().tabs.get_mut(&tab) {
            if let Some(url) = &result.url {
                entry.url = Some(url.clone());
            }
            result.new_tabs.append(&mut entry.new_tabs);
            result.downloads.append(&mut entry.downloads);
        }
        Ok(result)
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
    use tandem_core::{Control, NodeRef};

    use super::test_engine::{Calls, Recorder};
    use super::*;

    fn broker() -> Broker {
        recording_broker(Recorder::default()).0
    }

    fn recording_broker(engine: Recorder) -> (Broker, Calls) {
        let calls = engine.calls();
        let b = Broker::new(Arc::new(SessionStore::new())).with_backend(Arc::new(engine));
        (b, calls)
    }

    fn page_calls(calls: &Calls) -> Vec<String> {
        calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| !c.starts_with("open "))
            .cloned()
            .collect()
    }

    fn logged(b: &Broker, agent: AgentId) -> Vec<LogEntry> {
        b.log()
            .for_agent(agent)
            .into_iter()
            .map(|r| r.entry)
            .collect()
    }

    fn click(target: &str) -> Action {
        serde_json::from_value(serde_json::json!({ "kind": "click", "ref": target })).unwrap()
    }

    fn type_text(target: &str, text: &str) -> Action {
        serde_json::from_value(serde_json::json!({ "kind": "type", "ref": target, "text": text }))
            .unwrap()
    }

    async fn snapshot(b: &Broker, agent: AgentId, tab: TabId) -> Result<Snapshot, BrokerError> {
        b.snapshot(agent, tab, SnapshotOptions::default()).await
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
            snapshot(&b, agent, tab).await,
            Err(BrokerError::Paused { .. })
        ));

        b.hand_back(tab).unwrap();
        assert!(snapshot(&b, agent, tab).await.is_ok());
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

        snapshot(&b, alice, tab).await.unwrap();
        let _ = snapshot(&b, bob, tab).await;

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
        let (b, calls) = recording_broker(Recorder::default());
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();
        let url = url::Url::parse("https://example.com/login").unwrap();

        b.act(agent, tab, Action::Navigate { url: url.clone() })
            .await
            .unwrap();

        assert_eq!(page_calls(&calls), ["navigate https://example.com/login"]);
        assert_eq!(b.tabs(agent)[0].url, Some(url.clone()));
        assert_eq!(logged(&b, agent), [LogEntry::Act(Action::Navigate { url })]);
    }

    #[tokio::test]
    async fn click_and_type_run_on_the_page_and_are_logged() {
        let (b, calls) = recording_broker(Recorder::default());
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        b.act(agent, tab, click("e7")).await.unwrap();
        b.act(agent, tab, type_text("e8", "hi")).await.unwrap();

        assert_eq!(page_calls(&calls), ["click e7", "type e8 hi"]);
        assert_eq!(
            logged(&b, agent),
            [
                LogEntry::Act(click("e7")),
                LogEntry::Act(type_text("e8", "hi"))
            ]
        );
        assert!(matches!(
            logged(&b, agent)[0],
            LogEntry::Act(Action::Click { ref target, .. }) if *target == NodeRef::from("e7")
        ));
    }

    #[tokio::test]
    async fn other_agents_cannot_click_or_type() {
        let (b, calls) = recording_broker(Recorder::default());
        let (alice, bob) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(alice, EngineKind::Cef).await.unwrap();

        assert!(matches!(
            b.act(bob, tab, click("e1")).await,
            Err(BrokerError::NotOwner { .. })
        ));
        assert!(matches!(
            b.act(bob, tab, type_text("e1", "x")).await,
            Err(BrokerError::NotOwner { .. })
        ));
        assert!(matches!(
            b.act(bob, TabId::new(), click("e1")).await,
            Err(BrokerError::UnknownTab(_))
        ));
        assert!(page_calls(&calls).is_empty());
        assert!(logged(&b, bob).is_empty());
    }

    #[tokio::test]
    async fn paused_tabs_refuse_actions_until_handed_back() {
        let (b, calls) = recording_broker(Recorder::default());
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        b.request_human(agent, tab, "captcha").unwrap();
        assert!(matches!(
            b.act(agent, tab, click("e1")).await,
            Err(BrokerError::Paused { .. })
        ));
        b.hand_back(tab).unwrap();

        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.act(agent, tab, type_text("e1", "x")).await,
            Err(BrokerError::Paused { .. })
        ));
        assert!(page_calls(&calls).is_empty());

        b.hand_back(tab).unwrap();
        b.act(agent, tab, click("e1")).await.unwrap();
        assert_eq!(page_calls(&calls), ["click e1"]);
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
                LogEntry::RequestHuman {
                    reason: "2fa".into()
                },
                LogEntry::HandBack
            ]
        );
    }

    #[tokio::test]
    async fn pages_learn_their_agent_name() {
        let (b, calls) = recording_broker(Recorder::default());
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude-code");
        b.open_tab(agent, EngineKind::Cef).await.unwrap();
        let other = AgentId::new();
        b.open_tab(other, EngineKind::Cef).await.unwrap();
        let opened: Vec<String> = calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.starts_with("open "))
            .cloned()
            .collect();
        assert_eq!(opened, ["open claude-code", "open An agent"]);
    }

    #[tokio::test]
    async fn a_page_prompt_pauses_the_agent_until_answered() {
        let (b, _) = recording_broker(Recorder::prompt_on_open("example.com says hi"));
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
