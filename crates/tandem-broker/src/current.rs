//! Each agent's current tab: the one it opened or worked in last.
//!
//! Code mode lets a script leave its tab out, so a run need not carry a tab ID from the
//! run before. The broker keeps which tab that means, since it outlives a run.

use tandem_core::{AgentId, TabId};

use crate::Broker;

impl Broker {
    /// Notes that `agent` is working in `tab`. A tab the agent does not own is left out.
    pub fn use_tab(&self, agent: AgentId, tab: TabId) {
        let mut state = self.state();
        if state.tabs.get(&tab).is_some_and(|t| t.owner == agent) {
            state.current.insert(agent, tab);
        }
    }

    /// The tab `agent` opened or used last, while it is still the agent's. Else its only
    /// tab, if it has one.
    #[must_use]
    pub fn current_tab(&self, agent: AgentId) -> Option<TabId> {
        let state = self.state();
        let owned = |tab: &TabId| state.tabs.get(tab).is_some_and(|t| t.owner == agent);
        if let Some(tab) = state.current.get(&agent).filter(|t| owned(t)) {
            return Some(*tab);
        }
        let mut mine = state.tabs.iter().filter(|(_, t)| t.owner == agent);
        match (mine.next(), mine.next()) {
            (Some((id, _)), None) => Some(*id),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::test_engine::Recorder;

    #[tokio::test]
    async fn the_current_tab_follows_the_agent() {
        let b = Broker::new().with_backend(Arc::new(Recorder::default()));
        let (agent, other) = (AgentId::new(), AgentId::new());
        assert_eq!(b.current_tab(agent), None);
        let first = b.open_tab(agent).await.unwrap();
        let second = b.open_tab(agent).await.unwrap();
        assert_eq!(b.current_tab(agent), Some(second));
        b.use_tab(agent, first);
        assert_eq!(b.current_tab(agent), Some(first));

        // Another agent's tab never becomes current.
        let theirs = b.open_tab(other).await.unwrap();
        b.use_tab(agent, theirs);
        assert_eq!(b.current_tab(agent), Some(first));

        // A closed tab falls back to the only one left.
        b.close_tab(agent, first).unwrap();
        assert_eq!(b.current_tab(agent), Some(second));
    }
}
