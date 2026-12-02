//! The blocking section: whether tandem blocks ads and trackers. On by default.
//! A site can override it, in `tandem-session`. See ADR 0045.

use serde::{Deserialize, Serialize};

/// The blocking section.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BlockingSettings {
    /// Block ads and trackers in every tab, the human's and the agents', unless a
    /// site's override says otherwise.
    pub ads_and_trackers: bool,
}

impl Default for BlockingSettings {
    fn default() -> Self {
        Self {
            ads_and_trackers: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Settings;

    #[test]
    fn an_older_file_blocks() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert!(s.blocking.ads_and_trackers);
        Ok(())
    }

    #[test]
    fn turning_it_off_round_trips() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"blocking":{"ads_and_trackers":false}}"#)?;
        assert!(!s.blocking.ads_and_trackers);
        let back = serde_json::to_string(&s.blocking)?;
        assert_eq!(back, r#"{"ads_and_trackers":false}"#);
        Ok(())
    }
}
