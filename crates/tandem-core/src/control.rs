//! Who is driving a tab.

use serde::{Deserialize, Serialize};

/// Who currently controls a tab.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Control {
    /// The owning agent is driving.
    Agent,
    /// The agent asked for help and is paused until the human hands back.
    AwaitingHuman {
        /// Reason the agent gave.
        reason: String,
    },
    /// The agent tried something that cannot be undone, or page JavaScript on a new
    /// site. The tab waits until the human answers. See [`crate::approval`].
    AwaitingApproval {
        /// What the human is asked to approve.
        ask: crate::approval::Ask,
    },
    /// The human clicked in and took over. The agent is paused, and may take the tab
    /// back with `handBack`.
    Human,
    /// The human keeps the tab. The agent is paused and cannot take it back. Only the
    /// human hands it back.
    Kept,
}

impl Control {
    /// True when the owning agent may act on the tab.
    #[must_use]
    pub fn agent_may_act(&self) -> bool {
        matches!(self, Control::Agent)
    }
}

/// One of the human's tabs, as an agent sees it before taking it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct HumanTab {
    /// Tab ID, to pass to `take_tab`.
    pub id: crate::TabId,
    /// The page's URL.
    pub url: String,
    /// The page's title. Empty until the page reports one.
    pub title: String,
    /// The tab is the one the human is looking at.
    pub active: bool,
    /// An agent opened it, then disconnected, and the human has not used it since.
    /// The broker shows it only to agents of the same name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left: bool,
}
