//! How long closed tabs stay in the Closed list before they are forgotten.
//!
//! The list is saved with the session, so it survives a relaunch, except with
//! "Until you quit", which keeps it in memory only. Auto-archived tabs and tabs
//! an agent closed are kept the same way.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::appearance::Choice;

/// How long a closed tab stays in the Closed list.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KeepClosed {
    /// One hour.
    #[serde(rename = "1h")]
    Hour,
    /// One day.
    #[serde(rename = "24h")]
    Day,
    /// Seven days.
    #[serde(rename = "7d")]
    Week,
    /// Until tandem quits.
    #[default]
    #[serde(rename = "quit")]
    UntilQuit,
}

impl KeepClosed {
    /// How long a closed tab is kept, or `None` until tandem quits.
    #[must_use]
    pub fn after(self) -> Option<Duration> {
        const HOUR: u64 = 60 * 60;
        match self {
            Self::Hour => Some(Duration::from_secs(HOUR)),
            Self::Day => Some(Duration::from_secs(24 * HOUR)),
            Self::Week => Some(Duration::from_secs(7 * 24 * HOUR)),
            Self::UntilQuit => None,
        }
    }
}

impl Choice for KeepClosed {
    const ALL: &'static [Self] = &[Self::Hour, Self::Day, Self::Week, Self::UntilQuit];

    fn label(self) -> &'static str {
        match self {
            Self::Hour => "For 1 hour",
            Self::Day => "For 1 day",
            Self::Week => "For 7 days",
            Self::UntilQuit => "Until you quit",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_until_quit_by_default() {
        assert_eq!(KeepClosed::default(), KeepClosed::UntilQuit);
        assert_eq!(KeepClosed::UntilQuit.after(), None);
        assert_eq!(KeepClosed::Hour.after(), Some(Duration::from_secs(3600)));
        let json = serde_json::to_string(&KeepClosed::Day).unwrap();
        assert_eq!(json, "\"24h\"");
        assert_eq!(
            KeepClosed::Week.after(),
            Some(Duration::from_secs(7 * 86_400))
        );
        let week: KeepClosed = serde_json::from_str("\"7d\"").unwrap();
        assert_eq!(week, KeepClosed::Week);
    }
}
