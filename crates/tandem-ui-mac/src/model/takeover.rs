//! Human takeover: when input on an agent's page hands the tab to the human.
//!
//! The AppKit layer watches the real events the window receives and asks this module
//! what they mean. Only clicks and typing count. Scrolling and moving the pointer are
//! looking, not acting. Input an agent injects through CEF never reaches the window, so
//! anything that arrives here came from the human.

use tandem_core::{Control, TabId};

use super::browser::Browser;

/// Raw human input on a tab's page, as the window received it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageInput {
    /// A mouse button went down over the page.
    MouseDown,
    /// A key went down while the page had keyboard focus.
    KeyDown {
        /// Command was held. That makes it a chrome shortcut, not typing.
        command: bool,
    },
}

impl PageInput {
    /// True when this input means the human is acting in the page.
    #[must_use]
    pub fn takes_over(self) -> bool {
        match self {
            Self::MouseDown => true,
            Self::KeyDown { command } => !command,
        }
    }
}

impl Browser {
    /// The human clicked or typed in `tab`'s page.
    ///
    /// If an agent owns the tab and the human does not already have control, the tab
    /// moves to [`Control::Human`] and this returns the new control, so the caller can
    /// report it to the broker once. Otherwise it returns `None` and changes nothing.
    pub fn human_input(&mut self, tab: TabId, input: PageInput) -> Option<Control> {
        if !input.takes_over() {
            return None;
        }
        self.used_by_human(tab);
        let agent = self.tab(tab)?.agent.as_ref()?;
        if matches!(agent.control, Control::Human | Control::Kept) {
            return None;
        }
        let name = agent.name.clone();
        self.set_control(tab, Control::Human).ok()?;
        tracing::info!(%tab, agent = %name, ?input, "human took over");
        Some(Control::Human)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser_with_agent_tab() -> (Browser, TabId) {
        let mut b = Browser::new("Personal");
        let tab = b.open_agent_tab("claude", "https://a.test/", "");
        (b, tab)
    }

    fn control(b: &Browser, tab: TabId) -> Control {
        b.tab(tab)
            .and_then(|t| t.agent.as_ref())
            .map(|a| a.control.clone())
            .unwrap()
    }

    #[test]
    fn only_clicks_and_typing_take_over() {
        assert!(PageInput::MouseDown.takes_over());
        assert!(PageInput::KeyDown { command: false }.takes_over());
        assert!(!PageInput::KeyDown { command: true }.takes_over());
    }

    #[test]
    fn click_on_working_agent_tab_takes_over_once() {
        let (mut b, tab) = browser_with_agent_tab();

        assert_eq!(
            b.human_input(tab, PageInput::MouseDown),
            Some(Control::Human)
        );
        assert_eq!(control(&b, tab), Control::Human);

        // Later input is the human working. Nothing more to report.
        assert_eq!(b.human_input(tab, PageInput::MouseDown), None);
        assert_eq!(
            b.human_input(tab, PageInput::KeyDown { command: false }),
            None
        );
        assert_eq!(control(&b, tab), Control::Human);
    }

    #[test]
    fn typing_in_a_waiting_tab_takes_over() {
        let (mut b, tab) = browser_with_agent_tab();
        b.set_control(
            tab,
            Control::AwaitingHuman {
                reason: "captcha".into(),
            },
        )
        .unwrap();

        assert_eq!(
            b.human_input(tab, PageInput::KeyDown { command: false }),
            Some(Control::Human)
        );
        assert_eq!(control(&b, tab), Control::Human);
    }

    #[test]
    fn shortcuts_leave_the_agent_working() {
        let (mut b, tab) = browser_with_agent_tab();

        assert_eq!(
            b.human_input(tab, PageInput::KeyDown { command: true }),
            None
        );
        assert_eq!(control(&b, tab), Control::Agent);
    }

    #[test]
    fn human_tabs_and_unknown_tabs_are_ignored() {
        let mut b = Browser::new("Personal");
        let own = b.open_tab("https://a.test/", "");

        assert_eq!(b.human_input(own, PageInput::MouseDown), None);
        assert_eq!(b.human_input(TabId::new(), PageInput::MouseDown), None);
        assert!(b.tab(own).is_some_and(|t| t.agent.is_none()));
    }

    #[test]
    fn takeover_then_hand_back_returns_control_to_the_agent() {
        let (mut b, tab) = browser_with_agent_tab();
        b.human_input(tab, PageInput::MouseDown);

        b.set_control(tab, Control::Agent).unwrap();
        assert_eq!(control(&b, tab), Control::Agent);
        assert_eq!(
            b.human_input(tab, PageInput::MouseDown),
            Some(Control::Human)
        );
    }
}
