//! The links section: where a link from another app opens, such as one clicked in
//! Slack or Mail while tandem is the default browser.

use serde::{Deserialize, Serialize};

use crate::appearance::Choice;
use crate::link_rules::LinkRules;

/// The links section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LinkSettings {
    /// Where a link from another app opens when no rule covers it.
    pub from_other_apps: OtherAppLinks,
    /// Sites whose links open as a tab in a space of their own.
    pub rules: LinkRules,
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
        assert!(s.links.rules.list().is_empty());
        Ok(())
    }

    #[test]
    fn the_choice_round_trips() -> Result<(), serde_json::Error> {
        let s: Settings = serde_json::from_str(r#"{"links":{"from_other_apps":"tab"}}"#)?;
        assert_eq!(s.links.from_other_apps, OtherAppLinks::Tab);
        let back = serde_json::to_string(&s.links)?;
        assert_eq!(back, r#"{"from_other_apps":"tab","rules":[]}"#);
        Ok(())
    }

    #[test]
    fn rules_round_trip_and_a_bad_one_costs_only_itself() -> Result<(), serde_json::Error> {
        let good = r#"{"site":"github.com/work","space":"5e0c7f6e-3d0b-4a53-9b7a-0c5d6a1b2c3d"}"#;
        let json = format!(
            r#"{{"links":{{"from_other_apps":"tab","rules":[
                {{"site":"not a site","space":"5e0c7f6e-3d0b-4a53-9b7a-0c5d6a1b2c3d"}},
                {good},
                {{"site":"example.com","space":"Work"}},
                7]}}}}"#
        );
        let s: Settings = serde_json::from_str(&json)?;
        assert_eq!(s.links.from_other_apps, OtherAppLinks::Tab);
        assert_eq!(serde_json::to_string(&s.links.rules)?, format!("[{good}]"));
        Ok(())
    }

    #[test]
    fn labels_read_as_a_sentence() {
        let labels: Vec<_> = OtherAppLinks::ALL.iter().map(|l| l.label()).collect();
        assert_eq!(labels, ["In a quick window", "As a new tab"]);
    }
}
