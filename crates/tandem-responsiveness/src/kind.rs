//! What gets timed: kinds of input, the chrome actions the human waits on, and
//! whether tandem was in front while it happened.

use serde::{Deserialize, Serialize};

/// A kind of input event, as `sendEvent:` sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    /// A mouse or trackpad button going down or up.
    Click,
    /// A key going down or up, or a modifier changing.
    Key,
    /// A scroll wheel or trackpad scroll event.
    Scroll,
    /// A trackpad gesture: magnify, rotate, swipe or smart zoom.
    Gesture,
}

impl Input {
    /// Every kind, in report order.
    pub const ALL: [Input; 4] = [Input::Click, Input::Key, Input::Scroll, Input::Gesture];

    /// The name in logs, files and reports.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Input::Click => "click",
            Input::Key => "key",
            Input::Scroll => "scroll",
            Input::Gesture => "gesture",
        }
    }
}

/// A chrome action timed from its input to the frame that shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// Another tab comes to the front.
    TabSwitch,
    /// The command bar opens, for a new tab, the address, history or closed tabs.
    CommandBarOpen,
    /// A result picked in the command bar opens in a new tab.
    NewTab,
    /// The front tab closes.
    CloseTab,
    /// A split view opens or closes.
    SplitToggle,
    /// The sidebar shows or hides.
    SidebarToggle,
}

impl Action {
    /// Every action, in report order.
    pub const ALL: [Action; 6] = [
        Action::TabSwitch,
        Action::CommandBarOpen,
        Action::NewTab,
        Action::CloseTab,
        Action::SplitToggle,
        Action::SidebarToggle,
    ];

    /// The name in logs, files and reports.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Action::TabSwitch => "tab_switch",
            Action::CommandBarOpen => "command_bar_open",
            Action::NewTab => "new_tab",
            Action::CloseTab => "close_tab",
            Action::SplitToggle => "split_toggle",
            Action::SidebarToggle => "sidebar_toggle",
        }
    }
}

/// Whether the human could see tandem, and was using it, at a moment.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Shown {
    /// tandem was the active app with a window on screen. A hang here is felt.
    Front,
    /// A window was on screen, but another app was active.
    Behind,
    /// No window was on screen: minimized, covered, or the display asleep or locked.
    Hidden,
    /// Not known, such as before the app finished launching, or in older files.
    #[default]
    Unknown,
}

impl Shown {
    /// Every state, in report order.
    pub const ALL: [Shown; 4] = [Shown::Front, Shown::Behind, Shown::Hidden, Shown::Unknown];

    /// The state from whether tandem is the active app and has a window on screen.
    #[must_use]
    pub fn of(active: bool, visible: bool) -> Shown {
        match (active, visible) {
            (true, true) => Shown::Front,
            (false, true) => Shown::Behind,
            (_, false) => Shown::Hidden,
        }
    }

    /// A small number for the state, for an atomic.
    pub(crate) const fn index(self) -> u8 {
        match self {
            Shown::Front => 0,
            Shown::Behind => 1,
            Shown::Hidden => 2,
            Shown::Unknown => 3,
        }
    }

    /// The state an [`index`](Self::index) stands for.
    pub(crate) fn from_index(index: u8) -> Shown {
        match index {
            0 => Shown::Front,
            1 => Shown::Behind,
            2 => Shown::Hidden,
            _ => Shown::Unknown,
        }
    }

    /// The name in files and reports.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Shown::Front => "front",
            Shown::Behind => "behind",
            Shown::Hidden => "hidden",
            Shown::Unknown => "unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_serialized_form() -> Result<(), serde_json::Error> {
        for action in Action::ALL {
            assert_eq!(
                serde_json::to_string(&action)?,
                format!("\"{}\"", action.name())
            );
        }
        for input in Input::ALL {
            assert_eq!(
                serde_json::to_string(&input)?,
                format!("\"{}\"", input.name())
            );
        }
        for shown in Shown::ALL {
            assert_eq!(
                serde_json::to_string(&shown)?,
                format!("\"{}\"", shown.name())
            );
        }
        Ok(())
    }

    #[test]
    fn only_an_active_app_on_screen_is_in_front() {
        assert_eq!(Shown::of(true, true), Shown::Front);
        assert_eq!(Shown::of(false, true), Shown::Behind);
        assert_eq!(Shown::of(true, false), Shown::Hidden);
    }
}
