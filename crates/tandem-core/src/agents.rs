//! What happens to an agent as a whole, for the human's agents page. See ADR 0050.
//!
//! The broker makes these events and the chrome reads them. Steps on a page are in
//! [`crate::trail`], and changes of who controls a tab in [`crate::Control`].

use crate::{AgentId, TabId};

/// One thing that happened to an agent, outside the steps it took on a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentEvent {
    /// The agent connected and named itself, as its MCP client introduced itself.
    Connected {
        /// Its display name.
        name: String,
    },
    /// The agent began to hold a tab, one it opened or took from the human.
    Holds {
        /// The tab.
        tab: TabId,
        /// The tab is the human's, taken with `takeTab`.
        taken: bool,
    },
    /// The agent let go of a tab, by closing it, giving it back or leaving.
    LetGo {
        /// The tab.
        tab: TabId,
    },
    /// A call from the agent began, such as one `execute`. The trail's steps until
    /// [`AgentEvent::CallEnded`] belong to it.
    CallStarted {
        /// The tool's name.
        tool: String,
    },
    /// The agent said in one line what it is doing, for the human.
    Task {
        /// The line, trimmed to one short line.
        task: String,
    },
    /// The call ended.
    CallEnded {
        /// It answered without an error.
        ok: bool,
        /// How long it ran, in milliseconds.
        ms: u64,
    },
    /// The human paused the agent in every tab.
    Paused,
    /// The human let a paused agent carry on.
    Resumed,
    /// The human stopped the agent. It holds no tab and every later call fails.
    Stopped,
    /// The agent disconnected.
    Gone,
}

/// An event, with the agent it happened to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentNews {
    /// The agent.
    pub agent: AgentId,
    /// What happened.
    pub event: AgentEvent,
}
