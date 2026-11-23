//! Who is driving a tab, and which engine renders it.

use serde::{Deserialize, Serialize};

/// The engine a tab runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EngineKind {
    /// Headless light engine. No layout or paint.
    Lite,
    /// Visible Chromium tab via CEF.
    Cef,
}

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
    /// The human clicked in and took over. The agent is paused.
    Human,
}

impl Control {
    /// True when the owning agent may act on the tab.
    #[must_use]
    pub fn agent_may_act(&self) -> bool {
        matches!(self, Control::Agent)
    }
}
