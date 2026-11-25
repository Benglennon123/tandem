//! Actions an agent can take on a tab, and the record the broker keeps of them.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::ids::{ActionId, AgentId, TabId};

/// Something an agent asked a tab to do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    /// Load a URL.
    Navigate {
        /// Target URL.
        url: Url,
    },
    /// Click the node with this accessibility reference.
    Click {
        /// Node reference from [`crate::AxNode::node_ref`].
        node_ref: u64,
    },
    /// Type text into the node with this accessibility reference.
    Type {
        /// Node reference from [`crate::AxNode::node_ref`].
        node_ref: u64,
        /// Text to enter.
        text: String,
    },
    /// Read the accessibility tree.
    Snapshot,
    /// Ask the human to step in.
    RequestHuman {
        /// Why the agent needs help, shown to the human.
        reason: String,
    },
    /// The agent took control back after asking for the human.
    HandBack,
    /// Move the tab to another engine. Reloads the tab's last URL there.
    Escalate {
        /// Engine the tab moved to.
        to: crate::EngineKind,
    },
}

/// One line in an agent's action log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionRecord {
    /// Unique ID of this entry.
    pub id: ActionId,
    /// Agent that took the action.
    pub agent: AgentId,
    /// Tab the action targeted.
    pub tab: TabId,
    /// The action itself.
    pub action: Action,
    /// When the broker accepted it.
    pub at: SystemTime,
}
