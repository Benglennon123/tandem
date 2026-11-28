//! The appearance the chrome draws with, taken from the settings.
//!
//! [`Appearance`] turns the human's appearance settings into what the AppKit
//! layer needs: a forced light or dark mode, an accent token and how loudly agent
//! activity shows. See the Customization table in `docs/brand.md`.

use tandem_settings::{AgentAccent, AgentActivity, AppearanceSettings};

use super::agents::GroupState;
use crate::tokens::Accent;

/// What the chrome draws with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Appearance {
    /// The settings it came from.
    pub settings: AppearanceSettings,
}

impl From<AppearanceSettings> for Appearance {
    fn from(settings: AppearanceSettings) -> Self {
        Self { settings }
    }
}

/// The token for an accent setting.
#[must_use]
pub fn accent_token(accent: AgentAccent) -> Accent {
    match accent {
        AgentAccent::InkBlue => Accent::InkBlue,
        AgentAccent::Graphite => Accent::Graphite,
        AgentAccent::Moss => Accent::Moss,
        AgentAccent::Clay => Accent::Clay,
        AgentAccent::Plum => Accent::Plum,
    }
}

/// How an agent tab's state shows in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// It needs you. Always shown in the needs-you color.
    Alert,
    /// Working, in the accent, breathing.
    Live,
    /// Shown in ink, still.
    Quiet,
}

impl Appearance {
    /// `Some(true)` forces dark, `Some(false)` light, `None` follows the system.
    #[must_use]
    pub fn dark(&self) -> Option<bool> {
        self.settings.theme.dark()
    }

    /// The accent token for agent activity.
    #[must_use]
    pub fn accent(&self) -> Accent {
        accent_token(self.settings.accent)
    }

    /// How a group in `state` shows. With "Only when it needs me", working
    /// agents stay quiet and only a group that needs you stands out.
    #[must_use]
    pub fn tone(&self, state: GroupState) -> Tone {
        match (state, self.settings.agent_activity) {
            (GroupState::NeedsYou, _) => Tone::Alert,
            (GroupState::Working, AgentActivity::Everything) => Tone::Live,
            (GroupState::Working, AgentActivity::NeedsMeOnly) | (GroupState::Yours, _) => {
                Tone::Quiet
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use tandem_settings::{Choice, Theme};

    use super::*;

    fn with(f: impl FnOnce(&mut AppearanceSettings)) -> Appearance {
        let mut s = AppearanceSettings::default();
        f(&mut s);
        Appearance::from(s)
    }

    #[test]
    fn defaults_follow_the_system_in_ink_blue() {
        let a = Appearance::default();
        assert_eq!(a.dark(), None);
        assert_eq!(a.accent(), Accent::InkBlue);
        assert_eq!(a.accent(), crate::tokens::AGENT_ACCENT);
    }

    #[test]
    fn theme_forces_light_or_dark() {
        assert_eq!(with(|s| s.theme = Theme::Light).dark(), Some(false));
        assert_eq!(with(|s| s.theme = Theme::Dark).dark(), Some(true));
    }

    #[test]
    fn every_accent_maps_to_its_token_in_order() {
        for (setting, token) in AgentAccent::ALL.iter().zip(Accent::ALL) {
            assert_eq!(with(|s| s.accent = *setting).accent(), token);
        }
    }

    #[test]
    fn showing_everything_keeps_working_agents_live() {
        let a = Appearance::default();
        assert_eq!(a.tone(GroupState::Working), Tone::Live);
        assert_eq!(a.tone(GroupState::NeedsYou), Tone::Alert);
        assert_eq!(a.tone(GroupState::Yours), Tone::Quiet);
    }

    #[test]
    fn needs_me_only_quiets_working_agents_but_not_requests() {
        let a = with(|s| s.agent_activity = AgentActivity::NeedsMeOnly);
        assert_eq!(a.tone(GroupState::Working), Tone::Quiet);
        assert_eq!(a.tone(GroupState::NeedsYou), Tone::Alert);
    }
}
