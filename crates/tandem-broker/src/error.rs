//! Broker errors.

use tandem_core::{AgentId, EngineKind, TabId};
use tandem_engine::EngineError;

/// Errors returned by the broker.
#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    /// No tab with this ID.
    #[error("unknown tab {0}")]
    UnknownTab(TabId),
    /// The tab belongs to another agent.
    #[error("tab {tab} is owned by {owner}, not {agent}")]
    NotOwner {
        /// Tab in question.
        tab: TabId,
        /// Actual owner.
        owner: AgentId,
        /// Agent that tried to act.
        agent: AgentId,
    },
    /// The human has control. The agent must wait.
    #[error("tab {tab} is paused: human has control")]
    Paused {
        /// Tab in question.
        tab: TabId,
    },
    /// The requested engine is not registered.
    #[error("no {0:?} engine registered")]
    NoBackend(EngineKind),
    /// The engine failed.
    #[error(transparent)]
    Engine(#[from] EngineError),
}
