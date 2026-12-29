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
//! - **Letting go.** When an agent disconnects or finishes, [`Broker::agent_gone`] hands
//!   every tab it held to the human, still open. Only [`Broker::close_tab`] closes one.
//! - **Page prompts.** When a page an agent drives opens a JavaScript dialog or a
//!   permission prompt, the engine reports it through the tab's [`PageOwner`]. The tab
//!   moves to `AwaitingHuman` until the human answers, then goes back to the agent.
//! - **Approvals.** An action that cannot be undone, such as sending a message, waits
//!   in `AwaitingApproval` until the human allows it, and page JavaScript asks once
//!   per site. See [`Broker::answer`].
//! - **Popups and downloads.** A page an agent tab opens becomes a tab of the same
//!   agent, with `opener` set. Agent downloads get an ID for [`Broker::read_download`].
//! - **Recipes.** With a [`tandem_recipes::RecipeStore`], the broker keeps the store and
//!   each agent's last proven code mode run, for `save_recipe`.
//! - **Tailors.** With a [`tandem_tailors::TailorStore`], agents preview tailors in
//!   their tab and hand them to the human for review.
//! - **Logging.** Every accepted action is appended to the per-agent [`ActionLog`].
//! - **Trail.** Each action that worked goes to the [`TrailHook`] as a step the human
//!   can read, with its target named and secrets left out.
//! - **Replay.** After each action that worked, a picture of the tab goes to the
//!   [`FrameHook`] for the human's replay, never to an agent.
//!
//! Engines plug in through [`tandem_engine::EngineBackend`].

mod agents;
mod calls;
mod control;
mod current;
mod devlog;
mod download_text;
mod downloads;
mod error;
mod evaluate;
mod frames;
mod guard;
mod log;
mod page_prompts;
mod pages;
mod recipes;
mod screenshot;
mod scripts;
mod secrets;
mod signed_in;
mod site_rules;
mod tab;
mod tailors;
mod taken;
#[cfg(test)]
mod test_engine;
mod trail;
mod upload;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tandem_core::{Action, ActionResult, AgentId, LogEntry, Snapshot, SnapshotOptions, TabId};
use tandem_engine::{EngineBackend, EngineError, OpenPage, Page};
use tokio::sync::Mutex as AsyncMutex;

pub use agents::AgentHook;
pub use calls::ToolCall;
pub use control::ControlHook;
pub use download_text::{DownloadText, MAX_TEXT_BYTES};
pub use error::BrokerError;
pub use frames::FrameHook;
pub use guard::wait::Answers;
pub use log::ActionLog;
pub use tab::TabInfo;
pub use tailors::{TailorDraft, TailorProposal};
pub use trail::TrailHook;
pub use upload::{UploadPolicy, UploadRefused};

use secrets::{By, Reads};
use tab::TabEntry;

type PageHandle = Arc<AsyncMutex<Box<dyn Page>>>;

#[derive(Default)]
struct State {
    tabs: HashMap<TabId, TabEntry>,
    /// Tabs an agent opened and still held when it disconnected, with its name. Kept
    /// after the tab closes, since only the chrome hears of that. See `taken.rs`.
    left: HashMap<TabId, String>,
    pages: HashMap<TabId, PageHandle>,
    downloads: downloads::Downloads,
    on_control: Option<ControlHook>,
    on_trail: Option<TrailHook>,
    on_agent: Option<AgentHook>,
    /// Agents the human paused or stopped. See `agents.rs`.
    halts: agents::Halts,
    allowed: guard::Allowed,
    /// The tab each agent last worked in. See `current.rs`.
    current: HashMap<AgentId, TabId>,
    /// The sites each agent was told the rules of. See `site_rules.rs`.
    told: site_rules::Told,
}

/// The broker. Share it as `Arc<Broker>`.
pub struct Broker {
    state: Arc<Mutex<State>>,
    names: Mutex<HashMap<AgentId, String>>,
    backend: Option<Arc<dyn EngineBackend>>,
    log: ActionLog,
    uploads: UploadPolicy,
    recipes: Option<Arc<tandem_recipes::RecipeStore>>,
    tailors: Option<Arc<tandem_tailors::TailorStore>>,
    proven: Mutex<HashMap<AgentId, tandem_recipes::Proven>>,
    frames: Option<frames::Frames>,
    approvals: bool,
    sites: Arc<tandem_session::SitePermissions>,
    site_rules: Option<Arc<tandem_site_rules::SiteRuleStore>>,
}

impl std::fmt::Debug for Broker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Broker")
            .field("backend", &self.backend.is_some())
            .finish_non_exhaustive()
    }
}

impl Default for Broker {
    fn default() -> Self {
        Self::new()
    }
}

impl Broker {
    /// Creates a broker with no engine. Add it with [`Broker::with_backend`].
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: Arc::default(),
            names: Mutex::default(),
            backend: None,
            log: ActionLog::default(),
            uploads: UploadPolicy::default(),
            recipes: None,
            tailors: None,
            proven: Mutex::default(),
            frames: None,
            approvals: true,
            sites: Arc::default(),
            site_rules: None,
        }
    }

    /// Sets the folders `upload_file` may read from. None by default.
    #[must_use]
    pub fn with_uploads(mut self, uploads: UploadPolicy) -> Self {
        self.uploads = uploads;
        self
    }

    /// Registers the engine. A later backend replaces an earlier one.
    #[must_use]
    pub fn with_backend(mut self, backend: Arc<dyn EngineBackend>) -> Self {
        self.backend = Some(backend);
        self
    }

    /// The action log.
    #[must_use]
    pub fn log(&self) -> &ActionLog {
        &self.log
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock_state(&self.state)
    }

    /// Opens a tab owned by `agent`.
    ///
    /// Agent tabs share the human's profile, so a login done once is reused.
    ///
    /// # Errors
    /// [`BrokerError::NoBackend`] if no engine is registered, or an engine error.
    pub async fn open_tab(&self, agent: AgentId) -> Result<TabId, BrokerError> {
        self.admit(agent)?;
        let backend = self.backend.as_ref().ok_or(BrokerError::NoBackend)?;
        let tab = TabId::new();
        // Register the tab first, so a prompt the page raises at once finds it.
        self.state().tabs.insert(tab, TabEntry::new(agent));
        let request = OpenPage {
            tab,
            owner: self.page_owner(agent, tab),
        };
        let page = match backend.open_page(request).await {
            Ok(page) => page,
            Err(error) => {
                self.state().tabs.remove(&tab);
                return Err(error.into());
            }
        };
        {
            let mut state = self.state();
            agents::hold(&mut state, tab, Arc::new(AsyncMutex::new(page)));
            state.current.insert(agent, tab);
        }
        tracing::info!(%agent, %tab, "tab opened");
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
        drop(state);
        tabs.sort_by_key(|t| t.id);
        self.with_rules(tabs)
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
        state.halts.check(agent)?;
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
        let step = self.look_step(
            tab,
            trail::Look {
                root: options.root.as_ref(),
                query: options.query.as_deref(),
                ..trail::Look::default()
            },
        );
        let mut page = self.agent_page(By::Agent(agent), tab, Reads::Shown).await?;
        let mut snapshot = page.snapshot(options).await?;
        self.trail_read(tab, step, Some(&snapshot));
        let _ = self.first_rules(agent, self.tab_url(tab).as_ref());
        self.note_tailors(tab, &mut snapshot);
        Ok(snapshot)
    }

    /// Runs one action on a tab's page. An action that cannot be undone waits for the
    /// human first.
    ///
    /// A navigation's URL is remembered as the tab's last URL even if loading fails,
    /// so the tab list shows where the agent was headed.
    ///
    /// # Errors
    /// Authorization errors, [`BrokerError::NeedsApproval`], or an engine error.
    pub async fn act(
        &self,
        agent: AgentId,
        tab: TabId,
        action: Action,
    ) -> Result<ActionResult, BrokerError> {
        self.authorize(agent, tab)?;
        self.hold_commit(agent, tab, &action).await?;
        self.record(agent, tab, LogEntry::Act(action.clone()))?;
        let mut result = self.run(By::Agent(agent), tab, action).await?;
        let reached = result.url.clone().or_else(|| self.tab_url(tab));
        result.site_rules = self.first_rules(agent, reached.as_ref());
        let outcome = self
            .state()
            .tabs
            .get_mut(&tab)
            .and_then(|entry| entry.outcome.take());
        if let Some(outcome) = outcome {
            result.note = Some(match result.note.take() {
                Some(note) => format!("{outcome}. {note}"),
                None => outcome,
            });
        }
        Ok(result)
    }

    /// Runs an action the broker already let through, logged by the caller.
    pub(crate) async fn run(
        &self,
        by: By,
        tab: TabId,
        mut action: Action,
    ) -> Result<ActionResult, BrokerError> {
        let step = self.trail_step(tab, &action);
        if let Action::Upload { paths, .. } = &mut action {
            // The page only ever sees files the policy resolved.
            *paths = self.uploads.check(paths)?;
        }
        if let Action::Navigate { url } = &action {
            self.set_url(tab, Some(url.clone()));
        }
        let focus = match &action {
            Action::Click { target, .. } | Action::Type { target, .. } => Some(target.clone()),
            Action::PressKey { target, .. } => target.clone(),
            _ => None,
        };
        let mut page = self.agent_page(by, tab, Reads::of(&action)).await?;
        let mut closed = false;
        let mut result = match page.act(action).await {
            // A popup closes itself once it is done, as on a sign-in's "Allow".
            Err(EngineError::Closed) => {
                closed = true;
                ActionResult {
                    note: Some(CLOSED_NOTE.to_owned()),
                    ..ActionResult::at(None, "")
                }
            }
            other => other?,
        };
        // A click may have navigated. Keep the last URL current, and name the tabs
        // and downloads the page started since the last result.
        if let Some(entry) = self.state().tabs.get_mut(&tab) {
            if let Some(url) = &result.url {
                entry.url = Some(url.clone());
            }
            result.new_tabs.append(&mut entry.new_tabs);
            result.downloads.append(&mut entry.downloads);
            entry.dialog.clone_from(&result.dialog);
            if focus.is_some() {
                entry.focused = focus;
            }
        }
        self.trail_acted(tab, step, &result);
        if !closed {
            self.take_frame(tab, page);
        }
        Ok(result)
    }

    /// The tab's last URL.
    fn tab_url(&self, tab: TabId) -> Option<url::Url> {
        self.state().tabs.get(&tab).and_then(|t| t.url.clone())
    }

    fn set_url(&self, tab: TabId, url: Option<url::Url>) {
        if let (Some(entry), Some(url)) = (self.state().tabs.get_mut(&tab), url) {
            entry.url = Some(url);
        }
    }
}

/// The note on an action whose tab closed as it ran.
const CLOSED_NOTE: &str = "the tab closed. Go on in the tab that opened it";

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
        let b = Broker::new().with_backend(Arc::new(engine));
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
        let tab = b.open_tab(alice).await.unwrap();

        assert_eq!(b.tabs(alice).len(), 1);
        assert!(b.tabs(bob).is_empty());
        assert!(b.authorize(alice, tab).is_ok());
        assert!(matches!(
            b.authorize(bob, tab),
            Err(BrokerError::NotOwner { .. })
        ));
    }

    #[tokio::test]
    async fn a_click_that_closes_its_tab_says_so() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        let done = b.act(agent, tab, click("closes")).await.unwrap();
        assert_eq!(done.note.as_deref(), Some(CLOSED_NOTE));
    }

    #[tokio::test]
    async fn request_human_pauses_until_hand_back() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();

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
        let tab = b.open_tab(agent).await.unwrap();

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
        let tab = b.open_tab(alice).await.unwrap();

        snapshot(&b, alice, tab).await.unwrap();
        let _ = snapshot(&b, bob, tab).await;

        assert_eq!(b.log().for_agent(alice).len(), 1);
        assert!(b.log().for_agent(bob).is_empty());
    }

    #[tokio::test]
    async fn missing_backend_is_an_error() {
        let b = Broker::new();
        let err = b.open_tab(AgentId::new()).await.unwrap_err();
        assert!(matches!(err, BrokerError::NoBackend));
    }

    #[tokio::test]
    async fn navigate_remembers_the_url() {
        let (b, calls) = recording_broker(Recorder::default());
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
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
        let tab = b.open_tab(agent).await.unwrap();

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
        let tab = b.open_tab(alice).await.unwrap();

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
        let tab = b.open_tab(agent).await.unwrap();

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
        // The human had the tab, so its password fields are cleared first.
        assert_eq!(page_calls(&calls), ["clear_secrets", "click e1"]);
    }

    #[tokio::test]
    async fn agent_hand_back_takes_back_only_its_own_tab() {
        let b = broker();
        let (agent, other) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(agent).await.unwrap();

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
        b.agent_hand_back(agent, tab).unwrap();
        assert_eq!(b.tabs(agent)[0].control, Control::Agent);

        assert_eq!(
            logged(&b, agent),
            [
                LogEntry::RequestHuman {
                    reason: "2fa".into()
                },
                LogEntry::HandBack,
                LogEntry::HandBack
            ]
        );
    }

    #[tokio::test]
    async fn pages_learn_their_agent_name() {
        let (b, calls) = recording_broker(Recorder::default());
        let agent = AgentId::new();
        b.set_agent_name(agent, "claude-code");
        b.open_tab(agent).await.unwrap();
        let other = AgentId::new();
        b.open_tab(other).await.unwrap();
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
        let tab = b.open_tab(agent).await.unwrap();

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
    async fn a_page_asking_for_a_permission_leaves_the_tab_with_the_agent() {
        let (b, _) = recording_broker(Recorder::ask_on_open("example.com asks to notify"));
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();

        assert_eq!(b.all_tabs()[0].control, Control::Agent);
        let result = b.act(agent, tab, Action::Back).await.unwrap();
        assert_eq!(result.note.as_deref(), Some("example.com asks to notify"));
        // The note is told once.
        let result = b.act(agent, tab, Action::Back).await.unwrap();
        assert_eq!(result.note, None);
    }

    #[tokio::test]
    async fn nested_prompts_resume_after_the_last() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();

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
        let tab = b.open_tab(agent).await.unwrap();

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
