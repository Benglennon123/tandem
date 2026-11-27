//! Split view commands, their shortcuts and the tab menu's split entries.
//!
//! A tab in a split offers to swap the panes or end the split. Any other tab
//! offers to open beside the tab showing, or beside the next one, and only when
//! such a tab exists. See [`super::split`] for the rules.

use tandem_core::TabId;

use super::browser::Browser;
use super::keys::{Command, MenuGroup, Modifiers, Shortcut, shortcut};
use super::tab_menu::{MenuEntry, TabAction, item};

/// The split entries for `tab`'s menu. Empty when there is nothing to split with.
pub(super) fn entries(browser: &Browser, tab: TabId) -> Vec<MenuEntry> {
    if browser.split_of(tab).is_some() {
        return vec![
            item("Swap split panes", TabAction::SwapSplit, true),
            item("Close split view", TabAction::Unsplit, true),
        ];
    }
    if browser.split_partner(tab).is_some() {
        return vec![item("Open in split view", TabAction::Split, true)];
    }
    Vec::new()
}

/// A split view command, as [`Command::Split`] carries it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SplitCommand {
    /// Show the active tab beside its partner, or end its split.
    Toggle,
    /// Trade the panes of the split showing.
    Swap,
    /// Move focus to the pane without it.
    FocusOther,
}

impl SplitCommand {
    /// Encodes the command as a menu item tag, inside [`Command::tag`]'s range.
    #[must_use]
    pub fn tag(self) -> isize {
        match self {
            Self::Toggle => 29,
            Self::Swap => 30,
            Self::FocusOther => 31,
        }
    }

    /// Decodes a menu item tag.
    #[must_use]
    pub fn from_tag(tag: isize) -> Option<Self> {
        Some(match tag {
            29 => Self::Toggle,
            30 => Self::Swap,
            31 => Self::FocusOther,
            _ => return None,
        })
    }
}

/// The split view shortcuts, in menu order. Swapping has none: it is in the
/// tab menu and the command bar.
pub(super) fn shortcuts() -> [Shortcut; 2] {
    let opt_cmd = Modifiers::CMD_OPTION;
    [
        shortcut(
            Command::Split(SplitCommand::Toggle),
            "s",
            opt_cmd,
            "Split view",
            MenuGroup::Tab,
        ),
        shortcut(
            Command::Split(SplitCommand::FocusOther),
            "\\",
            opt_cmd,
            "Focus other pane",
            MenuGroup::Tab,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tab_menu::tab_menu;

    fn titles(entries: &[MenuEntry]) -> Vec<&str> {
        entries
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item { title, .. } | MenuEntry::Submenu { title, .. } => {
                    Some(title.as_str())
                }
                MenuEntry::Separator => None,
            })
            .collect()
    }

    #[test]
    fn a_lone_tab_offers_no_split() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://a.test/", "A");
        assert!(entries(&b, a).is_empty());
    }

    #[test]
    fn a_tab_with_company_offers_to_split() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://a.test/", "A");
        b.open_tab("https://b.test/", "B");
        assert_eq!(titles(&entries(&b, a)), ["Open in split view"]);
        let menu = tab_menu(&b, a);
        assert_eq!(titles(&menu)[..2], ["Duplicate tab", "Open in split view"]);
    }

    #[test]
    fn a_split_tab_offers_swap_and_close() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://a.test/", "A");
        let c = b.open_tab("https://b.test/", "B");
        b.split(a, c).unwrap();
        assert_eq!(
            titles(&entries(&b, c)),
            ["Swap split panes", "Close split view"]
        );
    }

    #[test]
    fn an_agent_tab_beside_only_agents_offers_nothing() {
        let mut b = Browser::new("Home");
        let one = b.open_agent_tab("claude", "https://a.test/", "");
        b.open_agent_tab("claude", "https://b.test/", "");
        assert!(entries(&b, one).is_empty());
    }
}
