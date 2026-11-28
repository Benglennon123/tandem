//! Handoff, takeover and engine escalation on [`Broker`].

use std::sync::Arc;

use tandem_core::{Action, AgentId, Control, EngineKind, TabId};
use tokio::sync::Mutex as AsyncMutex;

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
