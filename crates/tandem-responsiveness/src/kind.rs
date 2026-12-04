//! What gets timed: kinds of input and the chrome actions the human waits on.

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
        Ok(())
    }
}
