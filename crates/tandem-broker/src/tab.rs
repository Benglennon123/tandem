//! Tab bookkeeping.

use serde::Serialize;
use tandem_core::{AgentId, Control, EngineKind, SessionId, TabId};

use crate::BrokerError;

/// Broker-side record of a tab.
#[derive(Debug, Clone)]
pub(crate) struct TabEntry {
    pub(crate) owner: AgentId,
    pub(crate) session: SessionId,
    pub(crate) engine: EngineKind,
    pub(crate) control: Control,
}

impl TabEntry {
    pub(crate) fn new(owner: AgentId, session: SessionId, engine: EngineKind) -> Self {
        Self {
            owner,
            session,
            engine,
            control: Control::Agent,
        }
    }

    pub(crate) fn authorize(&self, agent: AgentId, tab: TabId) -> Result<(), BrokerError> {
        if self.owner != agent {
            return Err(BrokerError::NotOwner {
                tab,
                owner: self.owner,
                agent,
            });
        }
        if !self.control.agent_may_act() {
            return Err(BrokerError::Paused { tab });
        }
        Ok(())
    }

    pub(crate) fn info(&self, id: TabId) -> TabInfo {
        TabInfo {
            id,
            owner: self.owner,
            engine: self.engine,
            control: self.control.clone(),
        }
    }
}

/// Public view of a tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct TabInfo {
    /// Tab ID.
    pub id: TabId,
    /// Owning agent.
    pub owner: AgentId,
    /// Engine the tab runs in.
    pub engine: EngineKind,
    /// Who has control.
    pub control: Control,
}
