//! The updates section: whether tandem keeps itself up to date. See ADR 0021.

use serde::{Deserialize, Serialize};

/// The updates section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Check for a new version once a day, download it in the background, and
    /// install it the next time tandem quits. Off, updates only come from the menu.
    pub automatic: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self { automatic: true }
    }
}

#[cfg(test)]
mod tests {
    use crate::Settings;

    #[test]
    fn updates_are_automatic_by_default() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert!(s.updates.automatic);
        Ok(())
    }

    #[test]
    fn the_human_can_turn_them_off() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"updates":{"automatic":false}}"#)?;
        assert!(!s.updates.automatic);
        Ok(())
    }
}
