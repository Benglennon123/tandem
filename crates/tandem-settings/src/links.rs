//! The links section: where a link from another app opens, such as one clicked in
//! Slack or Mail while tandem is the default browser.

use serde::{Deserialize, Serialize};

use crate::appearance::Choice;

/// The links section.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkSettings {
    /// Where a link from another app opens.
    pub from_other_apps: OtherAppLinks,
}

/// Where a link from another app opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtherAppLinks {
    /// A small window of its own, over the app it came from. Closing it
    /// discards the page. A button moves it into a space as a tab.
    #[default]
    QuickWindow,
    /// A new tab in the active space of the window used last.
    Tab,
}

impl Choice for OtherAppLinks {
    const ALL: &'static [Self] = &[Self::QuickWindow, Self::Tab];

    fn label(self) -> &'static str {
        match self {
            Self::QuickWindow => "In a quick window",
            Self::Tab => "As a new tab",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    #[test]
    fn an_older_file_opens_links_in_a_quick_window() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"version":1}"#)?;
        assert_eq!(s.links.from_other_apps, OtherAppLinks::QuickWindow);
        Ok(())
    }

    #[test]
    fn the_choice_round_trips() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"links":{"from_other_apps":"tab"}}"#)?;
        assert_eq!(s.links.from_other_apps, OtherAppLinks::Tab);
        let back = serde_json::to_string(&s.links)?;
        assert_eq!(back, r#"{"from_other_apps":"tab"}"#);
        Ok(())
    }

    #[test]
    fn labels_read_as_a_sentence() {
        let labels: Vec<_> = OtherAppLinks::ALL.iter().map(|l| l.label()).collect();
        assert_eq!(labels, ["In a quick window", "As a new tab"]);
    }
}
