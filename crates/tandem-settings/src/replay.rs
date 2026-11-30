//! The replay section: whether agent tabs keep a picture of each step, for the
//! human's replay. The pictures stay on this Mac, in memory, until the tab closes.
//! See ADR 0034.

use serde::{Deserialize, Serialize};

/// The replay section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReplaySettings {
    /// Take a frame of an agent's tab after each step it takes.
    pub frames: bool,
}

impl Default for ReplaySettings {
    fn default() -> Self {
        Self { frames: true }
    }
}

#[cfg(test)]
mod tests {
    use crate::Settings;

    #[test]
    fn frames_are_on_unless_turned_off() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert!(s.replay.frames);
        let s: Settings = serde_json::from_str(r#"{"replay":{"frames":false}}"#)?;
        assert!(!s.replay.frames);
        Ok(())
    }
}
