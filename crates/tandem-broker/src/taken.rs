//! Tabs an agent takes from the human.
//!
//! [`Broker::human_tabs`] lists the human's tabs no agent holds. [`Broker::take_tab`]
//! makes one of them the agent's, under its own ID, with the page left where it is.
//! While the agent holds it, the usual rules apply: the human's click takes it over,
//! and only the agent that took it may act. [`Broker::release_tab`] gives it back, as
//! does the agent disconnecting. A taken tab is never closed by the agent.
//!
//! [`Broker::agent_gone`] lets go of every tab an agent held, the ones it opened too.
//! None of them closes. See ADR 0040.
//!
//! A tab on one of the browser's own pages, such as `chrome://webrtc-internals`, is
//! never listed or taken. See ADR 0066.

use std::sync::Arc;

use tandem_core::nav::is_browser_page;
use tandem_core::{AgentId, HumanTab, LogEntry, TabId};
use tandem_engine::EngineError;
use tandem_engine::OpenPage;
use tokio::sync::Mutex as AsyncMutex;

use crate::tab::TabEntry;
use crate::{Broker, BrokerError, PageHandle, control};

impl Broker {
    /// The human's tabs an agent may take: in normal windows, held by no agent, and
    /// not on one of the browser's own pages.
    pub async fn human_tabs(&self) -> Vec<HumanTab> {
        let Some(backend) = self.backend.as_ref() else {
            return Vec::new();
        };
        let mut tabs = backend.human_tabs().await;
        let state = self.state();
        tabs.retain(|t| !state.tabs.contains_key(&t.id) && !is_browser_page(&t.url));
        tabs
    }

    /// Takes one of the human's tabs for `agent`. The agent drives it as one of its
    /// own until it calls [`Broker::release_tab`] or disconnects. Taking a tab the
    /// agent already holds does nothing.
    ///
    /// # Errors
    /// [`BrokerError::NotOwner`] if another agent holds it, [`BrokerError::NoBackend`],
    /// or an engine error if the tab is not one of the human's or shows a browser page.
    pub async fn take_tab(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        let backend = self.backend.as_ref().ok_or(BrokerError::NoBackend)?;
        let at = backend
            .human_tabs()
            .await
            .into_iter()
            .find(|entry| entry.id == tab)
            .map(|entry| entry.url);
        if at.as_deref().is_some_and(is_browser_page) {
            tracing::info!(%agent, %tab, "refused to take a tab on a browser page");
            return Err(EngineError::Refused(BROWSER_PAGE.to_owned()).into());
        }
        {
            let mut state = self.state();
            state.halts.check(agent)?;
            if let Some(entry) = state.tabs.get(&tab) {
                return entry.check_owner(agent, tab);
            }
            // Register the tab first, so a prompt the page raises at once finds it.
            let mut entry = TabEntry::new(agent);
            entry.taken = true;
            // The human may have filled a password here. See ADR 0050.
            entry.scrub = 1;
            entry.hold.human_took();
            state.tabs.insert(tab, entry);
        }
        let url = at.and_then(|url| url::Url::parse(&url).ok());
        let request = OpenPage {
            tab,
            owner: self.page_owner(agent, tab),
        };
        let page = match backend.take_page(request).await {
            Ok(page) => page,
            Err(error) => {
                self.state().tabs.remove(&tab);
                return Err(error.into());
            }
        };
        {
            let mut state = self.state();
            if let Some(entry) = state.tabs.get_mut(&tab) {
                entry.url = url.clone();
            }
            crate::agents::hold(&mut state, tab, Arc::new(AsyncMutex::new(page)));
            control::notify(&state, tab);
        }
        let _ = self.first_rules(agent, url.as_ref());
        self.log.append(agent, tab, LogEntry::TakeTab);
        tracing::info!(%agent, %tab, "agent took a human tab");
        Ok(())
    }

    /// Gives a tab the agent took back to the human. Works even while the human has
    /// control, since the agent is letting go.
    ///
    /// # Errors
    /// [`BrokerError::UnknownTab`], [`BrokerError::NotOwner`], or
    /// [`BrokerError::NotTaken`] for a tab the agent opened itself.
    pub fn release_tab(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        let (scripted, page) = {
            let mut state = self.state();
            let entry = state.tabs.get(&tab).ok_or(BrokerError::UnknownTab(tab))?;
            entry.check_owner(agent, tab)?;
            if !entry.taken {
                return Err(BrokerError::NotTaken(tab));
            }
            (entry.scripted, release(&mut state, tab))
        };
        self.log.append(agent, tab, LogEntry::ReleaseTab);
        tracing::info!(%agent, %tab, "agent gave a tab back");
        // Dropping the page gives the tab back. Outside the lock, as it posts to the UI.
        if let Some(page) = page {
            crate::scripts::let_go(page, scripted);
        }
        Ok(())
    }

    /// The agent disconnected or finished. It lets go of every tab it held, and none
    /// of them closes: tabs it took go back to the human, and tabs it opened stay
    /// open as the human's, so they can see what it left. The chrome keeps their
    /// trail and replay. A popup it drove closes with it. See ADR 0040.
    pub fn agent_gone(&self, agent: AgentId) {
        // Said first, so the agents page reads the tabs let go as its leaving.
        self.agent_left(agent);
        self.let_go_of_all(agent);
        {
            let mut state = self.state();
            state.allowed.forget(agent);
            state.told.forget(agent);
        }
        self.forget_proven(agent);
    }

    /// Lets go of every tab `agent` holds, as [`Broker::agent_gone`] says.
    pub(crate) fn let_go_of_all(&self, agent: AgentId) {
        let pages: Vec<(bool, PageHandle)> = {
            let mut state = self.state();
            let held: Vec<(TabId, bool)> = state
                .tabs
                .iter()
                .filter(|(_, t)| t.owner == agent)
                .map(|(id, t)| (*id, t.scripted))
                .collect();
            held.into_iter()
                .filter_map(|(tab, scripted)| Some((scripted, release(&mut state, tab)?)))
                .collect()
        };
        if !pages.is_empty() {
            tracing::info!(%agent, tabs = pages.len(), "agent gone. its tabs went to the human");
        }
        // Dropping the pages hands the tabs over. Outside the lock, as it posts to the UI.
        for (scripted, page) in pages {
            crate::scripts::let_go(page, scripted);
        }
    }
}

/// Why a tab on a browser page cannot be taken.
const BROWSER_PAGE: &str =
    "that tab shows a browser page, which only the human may use. See tandem.listHumanTabs";

/// Takes a tab out of the broker. Dropping its page tells the chrome, which gives a
/// taken tab back or marks an opened one done, so the hook hears nothing here.
fn release(state: &mut crate::State, tab: TabId) -> Option<PageHandle> {
    crate::agents::forget(state, tab)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tandem_core::{Action, Control};
    use url::Url;

    use super::*;
    use crate::test_engine::Recorder;

    type Seen = Arc<Mutex<Vec<(TabId, Control)>>>;

    fn broker() -> (Broker, Recorder, Seen) {
        let recorder = Recorder::default();
        let seen: Seen = Arc::default();
        let hook: crate::ControlHook = Arc::new({
            let seen = Arc::clone(&seen);
            move |tab, control| seen.lock().unwrap().push((tab, control))
        });
        let broker = Broker::new()
            .with_backend(Arc::new(recorder.clone()))
            .with_control_hook(hook);
        (broker, recorder, seen)
    }

    fn navigate() -> Action {
        Action::Navigate {
            url: Url::parse("https://example.com/").unwrap(),
        }
    }

    #[tokio::test]
    async fn the_human_tabs_list_leaves_out_taken_ones() {
        let (b, recorder, _) = broker();
        let (one, two) = (TabId::new(), TabId::new());
        recorder.set_human_tabs(&[one, two]);
        assert_eq!(b.human_tabs().await.len(), 2);
        b.take_tab(AgentId::new(), one).await.unwrap();
        let left: Vec<TabId> = b.human_tabs().await.iter().map(|t| t.id).collect();
        assert_eq!(left, vec![two]);
    }

    #[tokio::test]
    async fn tabs_on_browser_pages_are_never_listed_or_taken() {
        let (b, recorder, _) = broker();
        let (agent, web, internals) = (AgentId::new(), TabId::new(), TabId::new());
        recorder.set_human_tabs(&[web, internals]);
        recorder.set_human_tab_url(internals, "chrome://webrtc-internals/");
        let listed: Vec<TabId> = b.human_tabs().await.iter().map(|t| t.id).collect();
        assert_eq!(listed, vec![web]);
        let err = b.take_tab(agent, internals).await.unwrap_err();
        assert!(err.to_string().contains("browser page"), "{err}");
        assert!(b.tabs(agent).is_empty());
        let calls = recorder.calls().lock().unwrap().clone();
        assert!(!calls.iter().any(|c| c.starts_with("take")), "{calls:?}");
        b.take_tab(agent, web).await.unwrap();
    }

    #[tokio::test]
    async fn a_taken_tab_is_driven_like_the_agents_own_and_given_back() {
        let (b, recorder, seen) = broker();
        let (agent, tab) = (AgentId::new(), TabId::new());
        recorder.set_human_tabs(&[tab]);
        b.take_tab(agent, tab).await.unwrap();
        assert!(b.tabs(agent)[0].taken);
        b.act(agent, tab, navigate()).await.unwrap();

        assert!(matches!(
            b.close_tab(agent, tab),
            Err(BrokerError::HumansTab(t)) if t == tab
        ));
        b.release_tab(agent, tab).unwrap();
        assert!(b.tabs(agent).is_empty());
        assert_eq!(recorder.calls().lock().unwrap().last().unwrap(), "release");
        assert_eq!(*seen.lock().unwrap(), vec![(tab, Control::Agent)]);
    }

    #[tokio::test]
    async fn a_taken_tab_is_cleared_of_passwords_before_the_agent_acts() {
        let (b, recorder, _) = broker();
        let (agent, tab) = (AgentId::new(), TabId::new());
        recorder.set_human_tabs(&[tab]);
        b.take_tab(agent, tab).await.unwrap();
        b.act(agent, tab, navigate()).await.unwrap();
        b.act(agent, tab, navigate()).await.unwrap();
        let calls = recorder.calls().lock().unwrap().clone();
        let page: Vec<&str> = calls
            .iter()
            .map(String::as_str)
            .filter(|c| !c.starts_with("take") && *c != "frame")
            .collect();
        assert_eq!(page[0], "clear_secrets", "{calls:?}");
        assert_eq!(page.iter().filter(|c| **c == "clear_secrets").count(), 1);
    }

    #[tokio::test]
    async fn only_the_agent_that_took_it_may_use_or_release_it() {
        let (b, recorder, _) = broker();
        let (alice, bob, tab) = (AgentId::new(), AgentId::new(), TabId::new());
        recorder.set_human_tabs(&[tab]);
        b.take_tab(alice, tab).await.unwrap();
        b.take_tab(alice, tab).await.unwrap();
        assert!(matches!(
            b.take_tab(bob, tab).await,
            Err(BrokerError::NotOwner { .. })
        ));
        assert!(matches!(
            b.release_tab(bob, tab),
            Err(BrokerError::NotOwner { .. })
        ));
    }

    #[tokio::test]
    async fn the_human_may_take_over_a_taken_tab_and_the_agent_may_still_let_go() {
        let (b, recorder, _) = broker();
        let (agent, tab) = (AgentId::new(), TabId::new());
        recorder.set_human_tabs(&[tab]);
        b.take_tab(agent, tab).await.unwrap();
        b.human_takeover(tab).unwrap();
        assert!(matches!(
            b.act(agent, tab, navigate()).await,
            Err(BrokerError::Paused { .. })
        ));
        b.release_tab(agent, tab).unwrap();
    }

    #[tokio::test]
    async fn a_tab_the_agent_opened_is_closed_not_released() {
        let (b, _, _) = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent).await.unwrap();
        assert!(matches!(
            b.release_tab(agent, tab),
            Err(BrokerError::NotTaken(t)) if t == tab
        ));
    }

    #[tokio::test]
    async fn taking_a_tab_the_human_does_not_have_fails_and_leaves_nothing() {
        let (b, _, _) = broker();
        let agent = AgentId::new();
        assert!(b.take_tab(agent, TabId::new()).await.is_err());
        assert!(b.tabs(agent).is_empty());
    }

    #[tokio::test]
    async fn disconnecting_hands_every_tab_to_the_human_and_closes_none() {
        let (b, recorder, _) = broker();
        let (agent, other, taken) = (AgentId::new(), AgentId::new(), TabId::new());
        recorder.set_human_tabs(&[taken]);
        b.take_tab(agent, taken).await.unwrap();
        let opened = b.open_tab(agent).await.unwrap();
        let kept = b.open_tab(other).await.unwrap();
        recorder.calls().lock().unwrap().clear();

        b.agent_gone(agent);
        assert!(b.tabs(agent).is_empty());
        let mut calls = recorder.calls().lock().unwrap().clone();
        calls.sort();
        // Let go of, both of them. Never closed.
        assert_eq!(calls, ["drop", "release"]);
        // The agent can no longer reach them. Another agent's tab is untouched.
        assert!(matches!(
            b.act(agent, opened, navigate()).await,
            Err(BrokerError::UnknownTab(_))
        ));
        assert!(matches!(
            b.close_tab(agent, opened),
            Err(BrokerError::UnknownTab(_))
        ));
        let left: Vec<TabId> = b.tabs(other).iter().map(|t| t.id).collect();
        assert_eq!(left, vec![kept]);
    }

    #[tokio::test]
    async fn a_tab_held_by_the_human_or_waiting_on_them_is_handed_over_too() {
        let (b, recorder, seen) = broker();
        let agent = AgentId::new();
        let mine = b.open_tab(agent).await.unwrap();
        let waiting = b.open_tab(agent).await.unwrap();
        b.human_takeover(mine).unwrap();
        b.request_human(agent, waiting, "sign in".to_owned())
            .unwrap();
        let before = seen.lock().unwrap().len();
        recorder.calls().lock().unwrap().clear();

        b.agent_gone(agent);
        assert!(b.tabs(agent).is_empty());
        assert_eq!(*recorder.calls().lock().unwrap(), ["drop", "drop"]);
        // The chrome hears it from the pages, not as a change of control.
        assert_eq!(seen.lock().unwrap().len(), before);
    }
}
