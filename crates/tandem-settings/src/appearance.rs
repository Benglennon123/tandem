//! The appearance section: the few looks the brand guide lets people choose.
//!
//! The options and defaults follow the Customization table in `docs/brand.md`.
//! Each choice is a small enum with every option in [`Choice::ALL`] and a label
//! in sentence case for settings.

use serde::{Deserialize, Serialize};

/// A setting with a fixed list of options.
pub trait Choice: Copy + PartialEq + Sized + 'static {
    /// Every option, in the order the guide lists them.
    const ALL: &'static [Self];
    /// The option as settings show it.
    fn label(self) -> &'static str;
}

/// Light, dark or whatever the system uses.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    /// Warm off-white paper. Files from before the rename say `paper`.
    #[serde(alias = "paper")]
    Light,
    /// Warm charcoal. Files from before the rename say `ink`.
    #[serde(alias = "ink")]
    Dark,
    /// Follow the system appearance.
    #[default]
    MatchSystem,
}

impl Theme {
    /// `Some(true)` for dark, `Some(false)` for light, `None` to follow the system.
    #[must_use]
    pub fn dark(self) -> Option<bool> {
        match self {
            Self::Light => Some(false),
            Self::Dark => Some(true),
            Self::MatchSystem => None,
        }
    }
}

impl Choice for Theme {
    const ALL: &'static [Self] = &[Self::Light, Self::Dark, Self::MatchSystem];

    fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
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

/// Which edge of the window the sidebar sits on. `Top` lays your tabs across
/// the top of the window in a strip instead.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SidebarSide {
    /// The default.
    #[default]
    Left,
    /// The right edge.
    Right,
    /// A strip of tabs across the top of the window.
    Top,
}

impl SidebarSide {
    /// True for the strip across the top.
    #[must_use]
    pub fn is_top(self) -> bool {
        self == Self::Top
    }
}

impl Choice for SidebarSide {
    const ALL: &'static [Self] = &[Self::Left, Self::Right, Self::Top];

    fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Top => "Top",
        }
    }
}

/// The Essentials grid's shape. Only these two: the grid always fills its
/// shape, so it holds no more tiles than one full grid.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EssentialsShape {
    /// Four across, two down. Eight tiles.
    #[default]
    FourByTwo,
    /// Three across, three down. Nine tiles.
    ThreeByThree,
}

impl EssentialsShape {
    /// Tiles across.
    #[must_use]
    pub fn columns(self) -> usize {
        match self {
            Self::FourByTwo => 4,
            Self::ThreeByThree => 3,
        }
    }

    /// Rows down.
    #[must_use]
    pub fn rows(self) -> usize {
        match self {
            Self::FourByTwo => 2,
            Self::ThreeByThree => 3,
        }
    }

    /// Tiles the full grid holds, and the most Essentials it takes.
    #[must_use]
    pub fn capacity(self) -> usize {
        self.columns() * self.rows()
    }
}

impl Choice for EssentialsShape {
    const ALL: &'static [Self] = &[Self::FourByTwo, Self::ThreeByThree];

    fn label(self) -> &'static str {
        match self {
            Self::FourByTwo => "4 by 2",
            Self::ThreeByThree => "3 by 3",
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
    /// The Essentials grid's shape.
    pub essentials: EssentialsShape,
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
        assert_eq!(a.essentials, EssentialsShape::FourByTwo);
    }

    #[test]
    fn essentials_come_in_two_full_shapes() {
        assert_eq!(EssentialsShape::FourByTwo.capacity(), 8);
        assert_eq!(EssentialsShape::ThreeByThree.capacity(), 9);
        assert_eq!(EssentialsShape::ThreeByThree.columns(), 3);
        assert_eq!(EssentialsShape::ALL.len(), 2);
        assert_eq!(
            serde_json::to_string(&EssentialsShape::ThreeByThree)
                .ok()
                .as_deref(),
            Some("\"three_by_three\"")
        );
    }

    #[test]
    fn themes_are_light_and_dark_and_old_files_still_load() {
        assert_eq!(Theme::Light.label(), "Light");
        assert_eq!(Theme::Dark.label(), "Dark");
        let old: Theme = serde_json::from_str("\"ink\"").unwrap_or_default();
        assert_eq!(old, Theme::Dark);
        let old: Theme = serde_json::from_str("\"paper\"").unwrap_or_default();
        assert_eq!(old, Theme::Light);
        assert_eq!(
            serde_json::to_string(&Theme::Dark).ok().as_deref(),
            Some("\"dark\"")
        );
    }

    #[test]
    fn labels_are_sentence_case() {
        assert_eq!(Theme::MatchSystem.label(), "Match system");
        assert_eq!(AgentAccent::InkBlue.label(), "Ink blue");
        assert_eq!(AgentActivity::NeedsMeOnly.label(), "Only when it needs me");
        assert_eq!(AgentAccent::ALL.len(), 5);
        assert_eq!(SidebarSide::Top.label(), "Top");
    }

    #[test]
    fn the_sidebar_can_sit_on_top_and_left_stays_the_default() {
        assert_eq!(SidebarSide::default(), SidebarSide::Left);
        assert_eq!(SidebarSide::ALL.last(), Some(&SidebarSide::Top));
        assert!(SidebarSide::Top.is_top() && !SidebarSide::Left.is_top());
        assert_eq!(
            serde_json::to_string(&SidebarSide::Top).ok().as_deref(),
            Some("\"top\"")
        );
    }

    #[test]
    fn theme_maps_to_dark_mode() {
        assert_eq!(Theme::Light.dark(), Some(false));
        assert_eq!(Theme::Dark.dark(), Some(true));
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
            theme: Theme::Dark,
            accent: AgentAccent::Plum,
            density: Density::Compact,
            sidebar_side: SidebarSide::Right,
            paper_grain: true,
            agent_activity: AgentActivity::NeedsMeOnly,
            essentials: EssentialsShape::ThreeByThree,
        };
        let json = serde_json::to_string(&a)?;
        assert!(json.contains(r#""agent_activity":"needs_me_only""#));
        assert_eq!(serde_json::from_str::<AppearanceSettings>(&json)?, a);
        Ok(())
    }
}
