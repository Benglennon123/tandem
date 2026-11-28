//! The context menu of the space header: renaming the space and choosing the
//! profile its tabs load in. The tab strip's space button opens the same menu
//! with every space listed first, so you switch and make spaces there too.
//!
//! Entries reuse [`MenuEntry`] and [`TabAction`], so the AppKit layer builds
//! this menu as it builds the tab menu.

use super::browser::{Browser, SpaceId};
use super::tab_menu::{MenuEntry, TabAction, item};

/// The menu for a space header, or nothing for a space this browser does not hold.
///
/// The Profile submenu lists Default and every named profile, with the space's
/// own greyed out, then "New profile", which makes one named after the space.
#[must_use]
pub fn space_menu(browser: &Browser, space: SpaceId) -> Vec<MenuEntry> {
    let Some(current) = browser.space(space).map(super::space::Space::profile) else {
        return Vec::new();
    };
    let choices = browser.profiles().choices();
    let mut profiles: Vec<MenuEntry> = choices
        .iter()
        .enumerate()
        .map(|(i, (profile, name))| item(name, TabAction::UseProfile(i), *profile != current))
        .collect();
    profiles.push(MenuEntry::Separator);
    profiles.push(item(
        "New profile",
        TabAction::UseProfile(choices.len()),
        true,
    ));
    vec![
        item("Rename space…", TabAction::RenameSpace, true),
        MenuEntry::Separator,
        MenuEntry::Submenu {
            title: format!("Profile: {}", browser.profiles().name_of(current)),
            entries: profiles,
        },
    ]
}

/// The menu of the tab strip's space button: every space, the one shown
/// greyed, then "New space…", then the space menu of the one shown. In the
/// strip this is where you switch spaces and pick the profile.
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

    fn profile_entries(menu: &[MenuEntry]) -> Vec<(String, TabAction, bool)> {
        let Some(MenuEntry::Submenu { entries, .. }) = menu.last() else {
            panic!("no profile submenu");
        };
        entries
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item {
                    title,
                    action,
                    enabled,
                } => Some((title.clone(), *action, *enabled)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn lists_default_then_profiles_with_the_current_one_greyed() {
        let mut b = Browser::default();
        let work = b.add_profile("Work").unwrap();
        let space = b.active_space().id();
        b.set_space_profile(space, Some(work)).unwrap();
        let menu = space_menu(&b, space);
        let Some(MenuEntry::Submenu { title, .. }) = menu.last() else {
            panic!("no profile submenu");
        };
        assert_eq!(title, "Profile: Work");
        assert_eq!(
            profile_entries(&menu),
            vec![
                ("Default".to_owned(), TabAction::UseProfile(0), true),
                ("Work".to_owned(), TabAction::UseProfile(1), false),
                ("New profile".to_owned(), TabAction::UseProfile(2), true),
            ]
        );
    }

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
        assert!(matches!(menu.last(), Some(MenuEntry::Submenu { .. })));
    }

    #[test]
    fn unknown_spaces_have_no_menu() {
        let mut other = Browser::default();
        let gone = other.add_space("Gone");
        assert!(space_menu(&Browser::default(), gone).is_empty());
    }

    #[test]
    fn actions_round_trip_through_tags() {
        for action in [
            TabAction::RenameSpace,
            TabAction::NewSpace,
            TabAction::UseProfile(0),
            TabAction::UseProfile(7),
        ] {
            assert_eq!(TabAction::from_tag(action.tag()), Some(action));
        }
        assert_eq!(
            TabAction::from_tag(TabAction::MoveToSpace(3).tag()),
            Some(TabAction::MoveToSpace(3))
        );
    }
}
