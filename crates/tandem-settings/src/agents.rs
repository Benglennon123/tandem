//! The agents section: whether tandem keeps what agents did, for the agents page.
//! It stays on this Mac, in the profile, for 30 days. See ADR 0050.

use serde::{Deserialize, Serialize};

/// The agents section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Keep each agent's history in the profile.
    pub keep_history: bool,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self { keep_history: true }
    }
}

#[cfg(test)]
mod tests {
    use crate::Settings;

    #[test]
    fn history_is_kept_unless_turned_off() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert!(s.agents.keep_history);
        let s: Settings = serde_json::from_str(r#"{"agents":{"keep_history":false}}"#)?;
        assert!(!s.agents.keep_history);
        Ok(())
    }
}
