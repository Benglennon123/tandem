//! The context menu of the space header: renaming the space and choosing the
//! profile its tabs load in.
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
    fn unknown_spaces_have_no_menu() {
        let mut other = Browser::default();
        let gone = other.add_space("Gone");
        assert!(space_menu(&Browser::default(), gone).is_empty());
    }

    #[test]
    fn actions_round_trip_through_tags() {
        for action in [
            TabAction::RenameSpace,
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
