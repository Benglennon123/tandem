//! The context menu of a tab row: which entries it shows and what they do.
//!
//! The AppKit layer turns [`tab_menu`] into an `NSMenu`. Each entry carries its
//! [`TabAction`] as an integer tag, as menu bar items carry a command.

use tandem_core::TabId;

use super::browser::{Browser, Section};

/// Something the tab menu can do to its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TabAction {
    /// Open a copy of the page below the tab.
    Duplicate,
    /// Move the tab to the space at this index.
    MoveToSpace(usize),
    /// Pin the tab.
    Pin,
    /// Unpin the tab.
    Unpin,
    /// Load the page the tab was pinned on.
    BackToPinned,
    /// Make the current page the pinned one.
    ReplacePinned,
    /// Close the unpinned tabs below this one.
    CloseBelow,
    /// Close every other unpinned tab in the space.
    CloseOthers,
    /// Close the tab. A pinned tab unloads.
    Close,
    /// Unpin and close a pinned tab, so it leaves the sidebar.
    Remove,
}

/// Lowest tag of a "Move to space" entry. The space index is added to it.
const SPACE_TAG: isize = 100;

impl TabAction {
    /// Encodes the action as a menu item tag. Never zero, AppKit's default tag.
    #[must_use]
    pub fn tag(self) -> isize {
        match self {
            Self::Duplicate => 1,
            Self::Pin => 2,
            Self::Unpin => 3,
            Self::BackToPinned => 4,
            Self::ReplacePinned => 5,
            Self::CloseBelow => 6,
            Self::CloseOthers => 7,
            Self::Close => 8,
            Self::Remove => 9,
            Self::MoveToSpace(i) => {
                SPACE_TAG + isize::try_from(i).unwrap_or(isize::MAX - SPACE_TAG)
            }
        }
    }

    /// Decodes a menu item tag.
    #[must_use]
    pub fn from_tag(tag: isize) -> Option<Self> {
        Some(match tag {
            1 => Self::Duplicate,
            2 => Self::Pin,
            3 => Self::Unpin,
            4 => Self::BackToPinned,
            5 => Self::ReplacePinned,
            6 => Self::CloseBelow,
            7 => Self::CloseOthers,
            8 => Self::Close,
            9 => Self::Remove,
            t if t >= SPACE_TAG => Self::MoveToSpace(usize::try_from(t - SPACE_TAG).ok()?),
            _ => return None,
        })
    }
}

/// One line of the tab menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuEntry {
    /// A clickable entry.
    Item {
        /// Title, sentence case.
        title: String,
        /// What it does.
        action: TabAction,
        /// False greys it out.
        enabled: bool,
    },
    /// An entry that opens a submenu.
    Submenu {
        /// Title, sentence case.
        title: String,
        /// The submenu's entries.
        entries: Vec<MenuEntry>,
    },
    /// A divider.
    Separator,
}

fn item(title: &str, action: TabAction, enabled: bool) -> MenuEntry {
    MenuEntry::Item {
        title: title.to_owned(),
        action,
        enabled,
    }
}

/// The menu for one tab row, or nothing for a tab this browser does not hold.
///
/// Pin entries are left out of agent tabs, which live in their own group, and
/// bulk closes are left out of them too: those close your tabs, not the agent's.
#[must_use]
pub fn tab_menu(browser: &Browser, tab: TabId) -> Vec<MenuEntry> {
    let (Some(t), Some(space_index)) = (browser.tab(tab), browser.space_index_of(tab)) else {
        return Vec::new();
    };
    let Some((section, _)) = browser.position(tab) else {
        return Vec::new();
    };
    let agent = section.holds_agents();
    let mut menu = vec![item("Duplicate tab", TabAction::Duplicate, true)];

    if browser.spaces().len() > 1 {
        let entries = browser
            .spaces()
            .iter()
            .enumerate()
            .map(|(i, s)| item(s.name(), TabAction::MoveToSpace(i), i != space_index))
            .collect();
        menu.push(MenuEntry::Submenu {
            title: "Move to space".to_owned(),
            entries,
        });
    }

    if !agent {
        menu.push(MenuEntry::Separator);
        if section == Section::Pinned {
            menu.push(item("Unpin tab", TabAction::Unpin, true));
            let away = t.left_pinned_page();
            menu.push(item("Back to pinned page", TabAction::BackToPinned, away));
            menu.push(item(
                "Replace pinned page with current",
                TabAction::ReplacePinned,
                away,
            ));
        } else {
            menu.push(item("Pin tab", TabAction::Pin, true));
        }
    }

    menu.push(MenuEntry::Separator);
    if !agent {
        let below = !browser.tabs_below(tab).is_empty();
        let others = !browser.other_tabs(tab).is_empty();
        menu.push(item("Close tabs below", TabAction::CloseBelow, below));
        menu.push(item("Close other tabs", TabAction::CloseOthers, others));
    }
    if section.keeps_tabs() {
        menu.push(item("Unload tab", TabAction::Close, true));
        menu.push(item("Remove pinned tab", TabAction::Remove, true));
    } else {
        menu.push(item("Close tab", TabAction::Close, true));
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(menu: &[MenuEntry]) -> Vec<&str> {
        menu.iter()
            .filter_map(|e| match e {
                MenuEntry::Item { title, .. } | MenuEntry::Submenu { title, .. } => {
                    Some(title.as_str())
                }
                MenuEntry::Separator => None,
            })
            .collect()
    }

    fn enabled(menu: &[MenuEntry], action: TabAction) -> Option<bool> {
        menu.iter().find_map(|e| match e {
            MenuEntry::Item {
                action: a, enabled, ..
            } if *a == action => Some(*enabled),
            _ => None,
        })
    }

    #[test]
    fn tags_round_trip() {
        let all = [
            TabAction::Duplicate,
            TabAction::MoveToSpace(0),
            TabAction::MoveToSpace(7),
            TabAction::Pin,
            TabAction::Unpin,
            TabAction::BackToPinned,
            TabAction::ReplacePinned,
            TabAction::CloseBelow,
            TabAction::CloseOthers,
            TabAction::Close,
            TabAction::Remove,
        ];
        for action in all {
            assert_ne!(action.tag(), 0);
            assert_eq!(TabAction::from_tag(action.tag()), Some(action));
        }
        assert_eq!(TabAction::from_tag(0), None);
        assert_eq!(TabAction::from_tag(-3), None);
    }

    #[test]
    fn plain_tab_menu() {
        let mut b = Browser::new("Home");
        let a = b.open_tab("https://a.test/", "A");
        let menu = tab_menu(&b, a);
        assert_eq!(
            titles(&menu),
            [
                "Duplicate tab",
                "Pin tab",
                "Close tabs below",
                "Close other tabs",
                "Close tab"
            ]
        );
        assert_eq!(enabled(&menu, TabAction::CloseBelow), Some(false));
        b.open_tab("https://b.test/", "B");
        assert_eq!(enabled(&tab_menu(&b, a), TabAction::CloseBelow), Some(true));
    }

    #[test]
    fn pinned_tab_offers_its_pinned_page() {
        let mut b = Browser::new("Home");
        let mail = b.open_tab("https://mail.test/", "Mail");
        b.set_pinned(mail, true).unwrap();
        let menu = tab_menu(&b, mail);
        assert!(titles(&menu).contains(&"Unpin tab"));
        assert!(titles(&menu).contains(&"Unload tab"));
        assert_eq!(enabled(&menu, TabAction::BackToPinned), Some(false));
        b.set_url(mail, "https://mail.test/other").unwrap();
        let menu = tab_menu(&b, mail);
        assert_eq!(enabled(&menu, TabAction::BackToPinned), Some(true));
        assert_eq!(enabled(&menu, TabAction::ReplacePinned), Some(true));
    }

    #[test]
    fn agent_tabs_have_no_pin_or_bulk_close() {
        let mut b = Browser::new("Home");
        b.add_space("Work");
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        let menu = tab_menu(&b, agent);
        assert_eq!(
            titles(&menu),
            ["Duplicate tab", "Move to space", "Close tab"]
        );
        let Some(MenuEntry::Submenu { entries, .. }) = menu.get(1) else {
            panic!("move to space submenu");
        };
        assert_eq!(enabled(entries, TabAction::MoveToSpace(0)), Some(false));
        assert_eq!(enabled(entries, TabAction::MoveToSpace(1)), Some(true));
    }

    #[test]
    fn unknown_tab_has_no_menu() {
        assert!(tab_menu(&Browser::default(), TabId::new()).is_empty());
    }
}
