//! Errors for the chrome model.

use tandem_core::TabId;

use crate::model::browser::SpaceId;

/// Everything that can go wrong in `tandem-ui-mac`.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum UiMacError {
    /// No tab with this ID exists.
    #[error("unknown tab {0}")]
    UnknownTab(TabId),
    /// No space with this ID exists.
    #[error("unknown space {0:?}")]
    UnknownSpace(SpaceId),
    /// The tab exists but no agent owns it.
    #[error("tab {0} is not an agent tab")]
    NotAgentTab(TabId),
    /// The tab has no tab in its space to show beside it.
    #[error("tab {0} has no tab to split with")]
    NoSplitPartner(TabId),
    /// The session file could not be read or written.
    #[error("session store: {0}")]
    SessionStore(String),
}
