//! Auto-archive: how long an unused human tab stays before it is closed.
//!
//! Archived tabs go to the closed tabs list, so "Reopen closed tab" brings them
//! back. Pinned tabs, Essentials, tabs in a folder and agent tabs are never
//! archived.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::appearance::Choice;

/// Time unused before a tab is archived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AutoArchive {
    /// Tabs stay until you close them.
    #[default]
    #[serde(rename = "off")]
    Off,
    /// Twelve hours.
    #[serde(rename = "12h")]
    Hours12,
    /// One day.
    #[serde(rename = "24h")]
    Hours24,
    /// One week.
    #[serde(rename = "7d")]
    Days7,
}

impl AutoArchive {
    /// The time unused before a tab is archived, or `None` when off.
    #[must_use]
    pub fn after(self) -> Option<Duration> {
        const HOUR: u64 = 60 * 60;
        match self {
            Self::Off => None,
            Self::Hours12 => Some(Duration::from_secs(12 * HOUR)),
            Self::Hours24 => Some(Duration::from_secs(24 * HOUR)),
            Self::Days7 => Some(Duration::from_secs(7 * 24 * HOUR)),
        }
    }
}

impl Choice for AutoArchive {
    const ALL: &'static [Self] = &[Self::Off, Self::Hours12, Self::Hours24, Self::Days7];

    fn label(self) -> &'static str {
        match self {
            Self::Off => "Never",
            Self::Hours12 => "After 12 hours",
            Self::Hours24 => "After 24 hours",
            Self::Days7 => "After 7 days",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_keeps_tabs() {
        assert_eq!(AutoArchive::default(), AutoArchive::Off);
        assert_eq!(AutoArchive::Off.after(), None);
    }

    #[test]
    fn each_option_has_its_time() {
        assert_eq!(
            AutoArchive::Hours12.after(),
            Some(Duration::from_secs(43_200))
        );
        assert_eq!(
            AutoArchive::Hours24.after(),
            Some(Duration::from_secs(86_400))
        );
        assert_eq!(
            AutoArchive::Days7.after(),
            Some(Duration::from_secs(604_800))
        );
    }

    #[test]
    fn short_names_on_disk() -> Result<(), serde_json::Error> {
        assert_eq!(serde_json::to_string(&AutoArchive::Days7)?, r#""7d""#);
        assert_eq!(
            serde_json::from_str::<AutoArchive>(r#""12h""#)?,
            AutoArchive::Hours12
        );
        Ok(())
    }
}
