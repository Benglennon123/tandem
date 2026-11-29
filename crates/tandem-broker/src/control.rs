//! Handoff and takeover on [`Broker`].

use tandem_core::{Action, AgentId, Control, TabId};

use crate::{Broker, BrokerError};

impl Broker {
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
    /// Use this when the human finished but did not hand back, or when the agent no
    /// longer needs help. It only undoes the agent's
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
}

#[cfg(test)]
mod tests {
    //! The human takes over an agent's tab, every agent call pauses, and the agent
    //! carries on once the human hands back.

    use std::sync::Arc;

    use tandem_core::EngineKind;
    use tandem_engine::fake::FakeEngine;
    use tandem_session::SessionStore;
    use url::Url;

    use super::*;

    fn broker() -> Broker {
        Broker::new(Arc::new(SessionStore::new())).with_backend(Arc::new(FakeEngine::new()))
    }

    fn page(path: &str) -> Url {
        Url::parse(&format!("https://example.com/{path}")).unwrap()
    }

    fn is_paused<T: std::fmt::Debug>(result: Result<T, BrokerError>, tab: TabId) -> bool {
        matches!(result, Err(BrokerError::Paused { tab: t }) if t == tab)
    }

    fn control(b: &Broker, tab: TabId) -> Control {
        b.all_tabs()
            .into_iter()
            .find(|t| t.id == tab)
            .map(|t| t.control)
            .unwrap()
    }

    #[tokio::test]
    async fn human_takeover_pauses_the_agent_until_the_human_hands_back() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();
        b.navigate(agent, tab, page("one")).await.unwrap();
        assert!(b.snapshot(agent, tab).await.is_ok());
        let logged = b.log().for_agent(agent).len();

        // The shell saw the human click in the page.
        b.human_takeover(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Human);

        // Every agent call is refused while the human drives.
        assert!(is_paused(b.snapshot(agent, tab).await, tab));
        assert!(is_paused(
            b.navigate(agent, tab, page("elsewhere")).await,
            tab
        ));
        assert!(is_paused(b.click(agent, tab, 1).await, tab));
        assert!(is_paused(b.type_text(agent, tab, 1, "x").await, tab));
        assert!(is_paused(b.request_human(agent, tab, "help"), tab));
        // The agent cannot hand the tab back to itself.
        assert!(is_paused(b.agent_hand_back(agent, tab), tab));
        assert_eq!(control(&b, tab), Control::Human);
        assert_eq!(
            b.log().for_agent(agent).len(),
            logged,
            "refused calls are not logged"
        );

        // More input from the human changes nothing.
        b.human_takeover(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Human);

        // The human hands back from the pill. The agent carries on.
        b.hand_back(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Agent);
        b.navigate(agent, tab, page("two")).await.unwrap();
        assert!(b.snapshot(agent, tab).await.is_ok());
    }

    #[tokio::test]
    async fn human_input_during_a_handoff_becomes_a_takeover() {
        let b = broker();
        let agent = AgentId::new();
        let tab = b.open_tab(agent, EngineKind::Cef).await.unwrap();

        b.request_human(agent, tab, "captcha").unwrap();
        b.human_takeover(tab).unwrap();
        assert_eq!(control(&b, tab), Control::Human);

        // The agent could undo its own request, but not a takeover.
        assert!(is_paused(b.agent_hand_back(agent, tab), tab));

        b.hand_back(tab).unwrap();
        assert!(b.snapshot(agent, tab).await.is_ok());
    }

    #[test]
    fn takeover_of_an_unknown_tab_fails() {
        let b = broker();
        let tab = TabId::new();
        assert!(matches!(
            b.human_takeover(tab),
            Err(BrokerError::UnknownTab(t)) if t == tab
        ));
    }

    #[tokio::test]
    async fn takeover_leaves_other_agents_tabs_alone() {
        let b = broker();
        let (alice, bob) = (AgentId::new(), AgentId::new());
        let taken = b.open_tab(alice, EngineKind::Cef).await.unwrap();
        let free = b.open_tab(bob, EngineKind::Cef).await.unwrap();

        b.human_takeover(taken).unwrap();
        assert!(is_paused(b.snapshot(alice, taken).await, taken));
        assert!(b.snapshot(bob, free).await.is_ok());
        assert_eq!(control(&b, free), Control::Agent);
    }
}
