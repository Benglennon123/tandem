//! The context menu of the space header: renaming the space. A space is its
//! own profile, so there is no profile to choose. The tab strip's space button opens the same menu
//! with every space listed first, so you switch and make spaces there too.
//!
//! Entries reuse [`MenuEntry`] and [`TabAction`], so the AppKit layer builds
//! this menu as it builds the tab menu.

use super::browser::{Browser, SpaceId};
use super::tab_menu::{MenuEntry, TabAction, item};

/// The menu for a space header, or nothing for a space this browser does not hold.
#[must_use]
pub fn space_menu(browser: &Browser, space: SpaceId) -> Vec<MenuEntry> {
    if browser.space(space).is_none() {
        return Vec::new();
    }
    vec![item("Rename space…", TabAction::RenameSpace, true)]
}

/// The menu of the tab strip's space button: every space, the one shown
/// greyed, then "New space…", then the space menu of the one shown. In the
/// strip this is where you switch and make spaces.
#[must_use]
pub fn switcher_menu(browser: &Browser) -> Vec<MenuEntry> {
    let active = browser.active_space_index();
    let mut entries: Vec<MenuEntry> = browser
        .spaces()
        .iter()
        .enumerate()
        .map(|(i, s)| item(s.name(), TabAction::MoveToSpace(i), i != active))
        .collect();
    entries.push(item("New space…", TabAction::NewSpace, true));
    entries.push(MenuEntry::Separator);
    entries.extend(space_menu(browser, browser.active_space().id()));
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switcher_lists_spaces_then_the_shown_spaces_menu() {
        let mut b = Browser::default();
        b.add_space("Work");
        let menu = switcher_menu(&b);
        let titles: Vec<(&str, bool)> = menu
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item { title, enabled, .. } => Some((title.as_str(), *enabled)),
                _ => None,
            })
            .collect();
        let first = b.spaces()[0].name().to_owned();
        assert_eq!(
            titles[0],
            (first.as_str(), false),
            "the shown space is greyed"
        );
        assert_eq!(titles[1], ("Work", true));
        assert_eq!(titles[2], ("New space…", true));
        assert_eq!(titles[3], ("Rename space…", true));
        assert_eq!(titles.len(), 4);
    }

    #[test]
    fn unknown_spaces_have_no_menu() {
        let mut other = Browser::default();
        let gone = other.add_space("Gone");
        assert!(space_menu(&Browser::default(), gone).is_empty());
    }

    #[test]
    fn actions_round_trip_through_tags() {
        for action in [TabAction::RenameSpace, TabAction::NewSpace] {
            assert_eq!(TabAction::from_tag(action.tag()), Some(action));
        }
        assert_eq!(
            TabAction::from_tag(TabAction::MoveToSpace(3).tag()),
            Some(TabAction::MoveToSpace(3))
        );
    }
}
