//! Tabs an agent takes from the human.
//!
//! [`Broker::human_tabs`] lists the human's tabs no agent holds. [`Broker::take_tab`]
//! makes one of them the agent's, under its own ID, with the page left where it is.
//! While the agent holds it, the usual rules apply: the human's click takes it over,
//! and only the agent that took it may act. [`Broker::release_tab`] gives it back, as
//! does the agent disconnecting. A taken tab is never closed by the agent.

use std::sync::Arc;

use tandem_core::{AgentId, EngineKind, HumanTab, LogEntry, TabId};
use tandem_engine::OpenPage;
use tokio::sync::Mutex as AsyncMutex;

use crate::tab::TabEntry;
use crate::{Broker, BrokerError, PageHandle, control};

impl Broker {
    /// The human's tabs an agent may take: in normal windows, held by no agent.
    pub async fn human_tabs(&self) -> Vec<HumanTab> {
        let Some(backend) = self.backends.get(&EngineKind::Cef) else {
            return Vec::new();
        };
        let mut tabs = backend.human_tabs().await;
        let state = self.state();
        tabs.retain(|t| !state.tabs.contains_key(&t.id));
        tabs
    }

    /// Takes one of the human's tabs for `agent`. The agent drives it as one of its
    /// own until it calls [`Broker::release_tab`] or disconnects. Taking a tab the
    /// agent already holds does nothing.
    ///
    /// # Errors
    /// [`BrokerError::NotOwner`] if another agent holds it, [`BrokerError::NoBackend`],
    /// or an engine error if the tab is not one of the human's.
    pub async fn take_tab(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        let backend = self
            .backends
            .get(&EngineKind::Cef)
            .ok_or(BrokerError::NoBackend(EngineKind::Cef))?;
        {
            let mut state = self.state();
            if let Some(entry) = state.tabs.get(&tab) {
                return entry.check_owner(agent, tab);
            }
            // Register the tab first, so a prompt the page raises at once finds it.
            let mut entry = TabEntry::new(agent, EngineKind::Cef);
            entry.taken = true;
            state.tabs.insert(tab, entry);
        }
        let request = OpenPage {
            tab,
            session: self.default_session,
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
            state.pages.insert(tab, Arc::new(AsyncMutex::new(page)));
            control::notify(&state, tab);
        }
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
        let page = {
            let mut state = self.state();
            let entry = state.tabs.get(&tab).ok_or(BrokerError::UnknownTab(tab))?;
            entry.check_owner(agent, tab)?;
            if !entry.taken {
                return Err(BrokerError::NotTaken(tab));
            }
            release(&mut state, tab)
        };
        self.log.append(agent, tab, LogEntry::ReleaseTab);
        tracing::info!(%agent, %tab, "agent gave a tab back");
        // Dropping the page gives the tab back. Outside the lock, as it posts to the UI.
        drop(page);
        Ok(())
    }

    /// The agent disconnected. Every tab it took goes back to the human. Tabs it
    /// opened stay, so the human can see what it left.
    pub fn agent_gone(&self, agent: AgentId) {
        let pages: Vec<PageHandle> = {
            let mut state = self.state();
            let taken: Vec<TabId> = state
                .tabs
                .iter()
                .filter(|(_, t)| t.owner == agent && t.taken)
                .map(|(id, _)| *id)
                .collect();
            taken
                .into_iter()
                .filter_map(|tab| release(&mut state, tab))
                .collect()
        };
        if !pages.is_empty() {
            tracing::info!(%agent, tabs = pages.len(), "agent gone. its taken tabs went back");
        }
        drop(pages);
        self.forget_proven(agent);
    }
}

/// Takes a taken tab out of the broker. Dropping its page tells the chrome, which
/// removes the agent from the tab, so the hook hears nothing here.
fn release(state: &mut crate::State, tab: TabId) -> Option<PageHandle> {
    state.tabs.remove(&tab);
    state.pages.remove(&tab)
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
        let broker = Broker::new(Arc::default())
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
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();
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
    async fn disconnecting_gives_taken_tabs_back_and_keeps_opened_ones() {
        let (b, recorder, _) = broker();
        let (agent, taken) = (AgentId::new(), TabId::new());
        recorder.set_human_tabs(&[taken]);
        b.take_tab(agent, taken).await.unwrap();
        let opened = b.open_tab(agent, EngineKind::Cef).await.unwrap();
        b.agent_gone(agent);
        let left: Vec<TabId> = b.tabs(agent).iter().map(|t| t.id).collect();
        assert_eq!(left, vec![opened]);
    }
}
