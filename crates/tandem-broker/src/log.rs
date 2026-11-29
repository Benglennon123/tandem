//! Per-agent action log.

use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use tandem_core::{ActionId, ActionRecord, AgentId, LogEntry, TabId};

/// Append-only log of every action the broker accepted.
///
/// In memory for now. Persisting it to disk is a later step.
#[derive(Debug, Default)]
pub struct ActionLog {
    entries: Mutex<Vec<ActionRecord>>,
}

impl ActionLog {
    /// Appends an entry and returns its ID.
    pub fn append(&self, agent: AgentId, tab: TabId, entry: LogEntry) -> ActionId {
        let id = ActionId::new();
        let record = ActionRecord {
            id,
            agent,
            tab,
            entry,
            at: SystemTime::now(),
        };
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(record);
        id
    }

    /// Every entry for one agent, oldest first.
    #[must_use]
    pub fn for_agent(&self, agent: AgentId) -> Vec<ActionRecord> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|r| r.agent == agent)
            .cloned()
            .collect()
    }
}
