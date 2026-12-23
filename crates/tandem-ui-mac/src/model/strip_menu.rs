//! The context menu of the tab strip's empty room. It holds what the sidebar
//! shows under your tabs and the strip has no room for: closed tabs and "Clear".

use super::browser::Browser;
use super::tab_menu::{MenuEntry, TabAction, item};

/// The menu for the empty part of the tab row.
#[must_use]
pub fn strip_menu(browser: &Browser) -> Vec<MenuEntry> {
    let closed = browser.closed_tab_count() > 0;
    let clear = !browser.clearable_tabs().is_empty();
    vec![
        item("New tab", TabAction::NewTab, true),
        item("Reopen closed tab", TabAction::ReopenClosed, closed),
        item("Closed tabs", TabAction::ShowClosed, closed),
        MenuEntry::Separator,
        item("Clear tabs", TabAction::Clear, clear),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(browser: &Browser) -> Vec<bool> {
        strip_menu(browser)
            .iter()
            .filter_map(|e| match e {
                MenuEntry::Item { enabled, .. } => Some(*enabled),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn it_offers_only_what_there_is_to_do() {
        let mut b = Browser::default();
        assert_eq!(enabled(&b), [true, false, false, false]);
        let tab = b.open_tab("https://a.test/", "");
        assert_eq!(enabled(&b), [true, false, false, true]);
        b.close(tab).unwrap();
        assert_eq!(enabled(&b), [true, true, true, false]);
    }

    #[test]
    fn its_actions_round_trip_through_tags() {
        for action in [
            TabAction::NewTab,
            TabAction::ReopenClosed,
            TabAction::ShowClosed,
            TabAction::Clear,
        ] {
            assert_eq!(TabAction::from_tag(action.tag()), Some(action));
        }
    }
}
