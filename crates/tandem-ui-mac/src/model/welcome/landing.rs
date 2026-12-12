//! Where the window lands when the welcome leaves.
//!
//! The welcome adds Essentials and imported Pinned folders without showing any of
//! them, so no page is open when it leaves. The window lands clean: a quiet sheet
//! with the command bar open, ready to type. When the welcome added pages, the
//! sidebar comes out so they are in view, instead of waiting in a closed sidebar.

use crate::model::{Browser, Sidebar};

/// What the window does as the welcome leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landing {
    /// Open the command bar, so the first thing to do is type.
    pub command_bar: bool,
    /// Bring the closed sidebar out, so added pages show.
    pub show_sidebar: bool,
}

impl Landing {
    /// The landing for this window, as the welcome leaves it.
    #[must_use]
    pub fn after_welcome(browser: &Browser, sidebar: &Sidebar) -> Self {
        Self {
            command_bar: browser.active_tab().is_none(),
            show_sidebar: sidebar.is_compact() && browser.tabs().next().is_some(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_window_opens_the_command_bar_and_keeps_the_sidebar_in() {
        let browser = Browser::new("Home");
        let landing = Landing::after_welcome(&browser, &Sidebar::first_run());
        assert_eq!(
            landing,
            Landing {
                command_bar: true,
                show_sidebar: false,
            }
        );
    }

    #[test]
    fn added_essentials_bring_the_sidebar_out_with_nothing_open() {
        let mut browser = Browser::new("Home");
        browser.add_essential_page("https://example.com/", "Example");
        browser.add_essential_page("https://example.org/", "Org");
        assert!(browser.active_tab().is_none());
        let landing = Landing::after_welcome(&browser, &Sidebar::first_run());
        assert_eq!(
            landing,
            Landing {
                command_bar: true,
                show_sidebar: true,
            }
        );
    }

    #[test]
    fn an_open_sidebar_stays_as_it_is() {
        let mut browser = Browser::new("Home");
        browser.add_essential_page("https://example.com/", "Example");
        let landing = Landing::after_welcome(&browser, &Sidebar::default());
        assert!(!landing.show_sidebar);
    }

    #[test]
    fn a_page_already_showing_needs_no_command_bar() {
        let mut browser = Browser::new("Home");
        browser.open_tab("https://example.com/", "Example");
        let landing = Landing::after_welcome(&browser, &Sidebar::first_run());
        assert!(!landing.command_bar);
    }
}
