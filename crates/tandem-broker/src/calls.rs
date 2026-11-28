//! The owning agent's last tool call on each tab.
//!
//! When the human takes a tab over, the shell asks which tool the agent called
//! last and how long ago, so a takeover can be tied to where the agent got stuck.
//! Only the tool's name and the time are kept, never its arguments.

use std::time::{Duration, Instant};

use tandem_core::{AgentId, TabId};

use crate::Broker;

/// The last tool an agent called on a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// The tool's name, such as `click`.
    pub tool: String,
    /// How long ago the call began.
    pub ago: Duration,
}

impl Broker {
    /// Notes that `agent` began calling `tool` on `tab`. A tab the agent does not
    /// own is left alone.
    pub fn note_tool_call(&self, agent: AgentId, tab: TabId, tool: &str) {
        let mut state = self.state();
        if let Some(entry) = state.tabs.get_mut(&tab)
            && entry.owner == agent
        {
            entry.last_call = Some((tool.to_owned(), Instant::now()));
        }
    }

    /// The owning agent's last tool call on `tab`, if it made one.
    #[must_use]
    pub fn last_tool_call(&self, tab: TabId) -> Option<ToolCall> {
        let state = self.state();
        let (tool, at) = state.tabs.get(&tab)?.last_call.as_ref()?;
        Some(ToolCall {
            tool: tool.clone(),
            ago: at.elapsed(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tandem_core::EngineKind;
    use tandem_engine_lite::LiteEngine;
    use tandem_session::SessionStore;

    use super::*;

    fn broker() -> Broker {
        let sessions = Arc::new(SessionStore::new());
        Broker::new(Arc::clone(&sessions)).with_backend(Arc::new(LiteEngine::new(sessions)))
    }

    #[tokio::test]
    async fn keeps_the_owners_last_call_only() {
        let b = broker();
        let (owner, other) = (AgentId::new(), AgentId::new());
        let tab = b.open_tab(owner, EngineKind::Lite).await.unwrap();
        assert_eq!(b.last_tool_call(tab), None);

        b.note_tool_call(owner, tab, "navigate");
        b.note_tool_call(owner, tab, "click");
        b.note_tool_call(other, tab, "snapshot");
        let last = b.last_tool_call(tab).unwrap();
        assert_eq!(last.tool, "click");
        assert!(last.ago < Duration::from_secs(5));

        assert_eq!(b.last_tool_call(TabId::new()), None);
    }
}
