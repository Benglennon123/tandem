//! Page prompts: a page an agent drives waits on the human.
//!
//! When a page opens a JavaScript dialog or a permission prompt, the engine reports
//! [`Attention`] through the tab's [`PageOwner`]. The tab moves to `AwaitingHuman`
//! until the human answers, then goes back to the agent. Agent names live here too,
//! so the prompt can say who is asking.

use std::sync::{Mutex, PoisonError};

use tandem_core::{AgentId, Control, TabId};
use tandem_engine::{Attention, AttentionHook, PageOwner};

use crate::{Arc, Broker, BrokerError, State, lock_state};

impl Broker {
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
    pub(crate) fn page_owner(&self, agent: AgentId, tab: TabId) -> PageOwner {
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
