//! The shortcuts section: the keys the human moved away from tandem's defaults.
//!
//! Only changes are kept. An action missing here has its default key, so a new
//! default in a later build reaches everyone who never touched that action.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The shortcuts section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutSettings {
    /// An action's stable id, such as `toggle_pin` or `select_tab_3`, and its key,
    /// such as `cmd+shift+p`. `None` means the human took the shortcut away.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, Option<String>>,
}

impl ShortcutSettings {
    /// True when every action has its default key.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.overrides.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn an_older_file_keeps_every_default() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert!(s.shortcuts.is_default());
        Ok(())
    }

    #[test]
    fn a_moved_key_and_a_removed_one_round_trip() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(
            r#"{"shortcuts":{"overrides":{"toggle_pin":"cmd+shift+p","duplicate_tab":null}}}"#,
        )?;
        assert_eq!(
            s.shortcuts.overrides.get("toggle_pin"),
            Some(&Some("cmd+shift+p".to_owned()))
        );
        assert_eq!(s.shortcuts.overrides.get("duplicate_tab"), Some(&None));
        let back = serde_json::to_string(&s.shortcuts)?;
        assert_eq!(
            back,
            r#"{"overrides":{"duplicate_tab":null,"toggle_pin":"cmd+shift+p"}}"#
        );
        Ok(())
    }

    #[test]
    fn defaults_write_nothing() -> Result<(), serde_json::Error> {
        let empty = serde_json::to_string(&ShortcutSettings::default())?;
        assert_eq!(empty, "{}");
        Ok(())
    }
}
