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

impl BrokerError {
    /// Every code [`BrokerError::code`] can return.
    pub const CODES: [&'static str; 11] = [
        "unknown_tab",
        "not_owner",
        "paused",
        "no_backend",
        "engine_unsupported",
        "engine_navigation",
        "engine_script",
        "engine_closed",
        "stale_ref",
        "obscured",
        "timeout",
    ];

    /// A short fixed code for the kind of error, such as `paused`. Unlike the
    /// message, it never holds a URL or anything a page said.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownTab(_) => "unknown_tab",
            Self::NotOwner { .. } => "not_owner",
            Self::Paused { .. } => "paused",
            Self::NoBackend(_) => "no_backend",
            Self::Engine(EngineError::Unsupported { .. }) => "engine_unsupported",
            Self::Engine(EngineError::Navigation { .. }) => "engine_navigation",
            Self::Engine(EngineError::Script(_)) => "engine_script",
            Self::Engine(EngineError::Closed) => "engine_closed",
            Self::Engine(EngineError::StaleRef(_)) => "stale_ref",
            Self::Engine(EngineError::Obscured { .. }) => "obscured",
            Self::Engine(EngineError::Timeout(_)) => "timeout",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_listed() {
        let tab = TabId::new();
        let errors = [
            BrokerError::UnknownTab(tab),
            BrokerError::NotOwner {
                tab,
                owner: AgentId::new(),
                agent: AgentId::new(),
            },
            BrokerError::Paused { tab },
            BrokerError::NoBackend(EngineKind::Cef),
            BrokerError::Engine(EngineError::Unsupported {
                engine: EngineKind::Cef,
                what: "x".into(),
            }),
            BrokerError::Engine(EngineError::Script("x".into())),
            BrokerError::Engine(EngineError::Closed),
            BrokerError::Engine(EngineError::StaleRef("e1".into())),
            BrokerError::Engine(EngineError::Obscured {
                by: "dialog".into(),
                name: "Cookies".into(),
            }),
            BrokerError::Engine(EngineError::Timeout("text".into())),
        ];
        for e in &errors {
            assert!(BrokerError::CODES.contains(&e.code()), "{e}");
        }
        assert_eq!(BrokerError::Paused { tab }.code(), "paused");
    }
}
