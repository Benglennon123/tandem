//! The appearance section: the few looks the brand guide lets people choose.
//!
//! The options and defaults follow the Customization table in `docs/brand.md`.
//! Each choice is a small enum with every option in [`Choice::ALL`] and a label
//! in sentence case for the settings window.

use serde::{Deserialize, Serialize};

/// A setting with a fixed list of options.
pub trait Choice: Copy + PartialEq + Sized + 'static {
    /// Every option, in the order the guide lists them.
    const ALL: &'static [Self];
    /// The option as the settings window shows it.
    fn label(self) -> &'static str;
}

/// Light, dark or whatever the system uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Light: warm off-white paper.
    Paper,
    /// Dark: warm charcoal.
    Ink,
    /// Follow the system appearance.
    #[default]
    MatchSystem,
}

impl Theme {
    /// `Some(true)` for dark, `Some(false)` for light, `None` to follow the system.
    #[must_use]
    pub fn dark(self) -> Option<bool> {
        match self {
            Self::Paper => Some(false),
            Self::Ink => Some(true),
            Self::MatchSystem => None,
        }
    }
}

impl Choice for Theme {
    const ALL: &'static [Self] = &[Self::Paper, Self::Ink, Self::MatchSystem];

    fn label(self) -> &'static str {
        match self {
            Self::Paper => "Paper",
            Self::Ink => "Ink",
            Self::MatchSystem => "Match system",
        }
    }
}

/// The color that marks agent activity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentAccent {
    /// The default blue.
    #[default]
    InkBlue,
    /// A warm grey.
    Graphite,
    /// Green.
    Moss,
    /// Terracotta.
    Clay,
    /// Purple.
    Plum,
}

impl Choice for AgentAccent {
    const ALL: &'static [Self] = &[
        Self::InkBlue,
        Self::Graphite,
        Self::Moss,
        Self::Clay,
        Self::Plum,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::InkBlue => "Ink blue",
            Self::Graphite => "Graphite",
            Self::Moss => "Moss",
            Self::Clay => "Clay",
            Self::Plum => "Plum",
        }
    }
}

/// How much room rows get.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    /// The default spacing.
    #[default]
    Comfortable,
    /// Tighter rows.
    Compact,
}

impl Choice for Density {
    const ALL: &'static [Self] = &[Self::Comfortable, Self::Compact];

    fn label(self) -> &'static str {
        match self {
            Self::Comfortable => "Comfortable",
            Self::Compact => "Compact",
        }
    }
}

/// Which edge of the window the sidebar sits on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarSide {
    /// The default.
    #[default]
    Left,
    /// The right edge.
    Right,
}

impl Choice for SidebarSide {
    const ALL: &'static [Self] = &[Self::Left, Self::Right];

    fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
}

/// How loudly the chrome shows what agents are doing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentActivity {
    /// Working agents show the accent and breathe.
    #[default]
    Everything,
    /// Agents stay quiet until they need you.
    NeedsMeOnly,
}

impl Choice for AgentActivity {
    const ALL: &'static [Self] = &[Self::Everything, Self::NeedsMeOnly];

    fn label(self) -> &'static str {
        match self {
            Self::Everything => "Show everything",
            Self::NeedsMeOnly => "Only when it needs me",
        }
    }
}

/// The appearance section.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    /// Light, dark or the system's choice.
    pub theme: Theme,
    /// The agent accent.
    pub accent: AgentAccent,
    /// Row spacing.
    pub density: Density,
    /// Which side the sidebar sits on.
    pub sidebar_side: SidebarSide,
    /// A faint paper texture on the sidebar.
    pub paper_grain: bool,
    /// How much agent activity shows.
    pub agent_activity: AgentActivity,
}

/// The position of `value` in `T::ALL`, or 0 if it is missing.
#[must_use]
pub fn index_of<T: Choice>(value: T) -> usize {
    T::ALL.iter().position(|v| *v == value).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_follow_the_brand_guide() {
        let a = AppearanceSettings::default();
        assert_eq!(a.theme, Theme::MatchSystem);
        assert_eq!(a.accent, AgentAccent::InkBlue);
        assert_eq!(a.density, Density::Comfortable);
        assert_eq!(a.sidebar_side, SidebarSide::Left);
        assert!(!a.paper_grain);
        assert_eq!(a.agent_activity, AgentActivity::Everything);
    }

    #[test]
    fn labels_are_sentence_case() {
        assert_eq!(Theme::MatchSystem.label(), "Match system");
        assert_eq!(AgentAccent::InkBlue.label(), "Ink blue");
        assert_eq!(AgentActivity::NeedsMeOnly.label(), "Only when it needs me");
        assert_eq!(AgentAccent::ALL.len(), 5);
    }

    #[test]
    fn theme_maps_to_dark_mode() {
        assert_eq!(Theme::Paper.dark(), Some(false));
        assert_eq!(Theme::Ink.dark(), Some(true));
        assert_eq!(Theme::MatchSystem.dark(), None);
    }

    #[test]
    fn index_of_finds_each_option() {
        for (i, accent) in AgentAccent::ALL.iter().enumerate() {
            assert_eq!(index_of(*accent), i);
        }
    }

    #[test]
    fn round_trips_through_json() -> Result<(), serde_json::Error> {
        let a = AppearanceSettings {
            theme: Theme::Ink,
            accent: AgentAccent::Plum,
            density: Density::Compact,
            sidebar_side: SidebarSide::Right,
            paper_grain: true,
            agent_activity: AgentActivity::NeedsMeOnly,
        };
        let json = serde_json::to_string(&a)?;
        assert!(json.contains(r#""agent_activity":"needs_me_only""#));
        assert_eq!(serde_json::from_str::<AppearanceSettings>(&json)?, a);
        Ok(())
    }
}
