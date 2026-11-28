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
    /// The light engine cannot do this, and there is no CEF engine to escalate to.
    #[error(
        "tab {tab} needs the CEF engine, but no CEF engine is registered in this process \
         (light engine said: {source})"
    )]
    CannotEscalate {
        /// Tab in question.
        tab: TabId,
        /// The light engine's refusal.
        source: Box<EngineError>,
    },
    /// The engine failed.
    #[error(transparent)]
    Engine(#[from] EngineError),
}

impl BrokerError {
    /// Every code [`BrokerError::code`] can return.
    pub const CODES: [&'static str; 9] = [
        "unknown_tab",
        "not_owner",
        "paused",
        "no_backend",
        "cannot_escalate",
        "engine_unsupported",
        "engine_navigation",
        "engine_script",
        "engine_closed",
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
            Self::CannotEscalate { .. } => "cannot_escalate",
            Self::Engine(EngineError::Unsupported { .. }) => "engine_unsupported",
            Self::Engine(EngineError::Navigation { .. }) => "engine_navigation",
            Self::Engine(EngineError::Script(_)) => "engine_script",
            Self::Engine(EngineError::Closed) => "engine_closed",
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
            BrokerError::CannotEscalate {
                tab,
                source: Box::new(EngineError::Closed),
            },
            BrokerError::Engine(EngineError::Unsupported {
                engine: EngineKind::Lite,
                what: "x".into(),
            }),
            BrokerError::Engine(EngineError::Script("x".into())),
            BrokerError::Engine(EngineError::Closed),
        ];
        for e in &errors {
            assert!(BrokerError::CODES.contains(&e.code()), "{e}");
        }
        assert_eq!(BrokerError::Paused { tab }.code(), "paused");
    }
}
