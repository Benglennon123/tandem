//! What VoiceOver says about the toolbar, the address bar and the tool shelf.

use super::Access;
use crate::model::layout::ToolbarButton;

/// A toolbar button. `compact` is true while the sidebar hides, `loading` while
/// the page loads, so the button says what pressing it does now.
#[must_use]
pub fn toolbar(button: ToolbarButton, compact: bool, loading: bool) -> Access {
    Access::button(match button {
        ToolbarButton::Sidebar if compact => "Show sidebar",
        ToolbarButton::Sidebar => "Hide sidebar",
        ToolbarButton::Back => "Back",
        ToolbarButton::Forward => "Forward",
        ToolbarButton::Reload if loading => "Stop loading",
        ToolbarButton::Reload => "Reload page",
    })
}

/// The address bar: what the page is, and that pressing it edits it.
#[must_use]
pub fn address(shown: &str) -> Access {
    let label = if shown.trim().is_empty() {
        "Address".to_owned()
    } else {
        format!("Address, {}", shown.trim())
    };
    Access::button(label).with_help("Edit the address or search")
}

/// The copy button at the address bar's end.
#[must_use]
pub fn copy_url() -> Access {
    Access::button("Copy URL")
}

/// The tab strip's space button, which names the space shown.
#[must_use]
pub fn spaces(shown: &str) -> Access {
    Access::button(format!("Space, {}", shown.trim())).with_help("Switch, make or rename spaces")
}

/// The gear that opens settings.
#[must_use]
pub fn settings() -> Access {
    Access::button("Settings")
}

/// The downloads button.
#[must_use]
pub fn downloads(running: usize) -> Access {
    let label = match running {
        0 => "Downloads".to_owned(),
        1 => "Downloads, 1 running".to_owned(),
        n => format!("Downloads, {n} running"),
    };
    Access::button(label)
}

/// The agents button, which says when an agent waits on you.
#[must_use]
pub fn agents(needs_you: bool) -> Access {
    Access::button(if needs_you {
        "Agents and site rules, an agent needs you"
    } else {
        "Agents and site rules"
    })
}

/// The account button, signed in as `email` or signed out.
#[must_use]
pub fn account(email: Option<&str>) -> Access {
    match email {
        Some(email) => Access::button(format!("Account, signed in as {email}")),
        None => Access::button("Sign in to tandem"),
    }
}

/// The restart to update button.
#[must_use]
pub fn update(version: &str) -> Access {
    Access::button(format!("Restart to update to tandem {version}"))
}

#[cfg(test)]
mod tests {
    use super::super::assert_good_label;
    use super::*;

    #[test]
    fn buttons_say_what_pressing_does_now() {
        assert_eq!(
            toolbar(ToolbarButton::Sidebar, true, false).label,
            "Show sidebar"
        );
        assert_eq!(
            toolbar(ToolbarButton::Sidebar, false, false).label,
            "Hide sidebar"
        );
        assert_eq!(
            toolbar(ToolbarButton::Reload, false, true).label,
            "Stop loading"
        );
        assert_eq!(
            toolbar(ToolbarButton::Reload, false, false).label,
            "Reload page"
        );
    }

    #[test]
    fn the_address_says_the_page() {
        assert_eq!(address("mail.example").label, "Address, mail.example");
        assert_eq!(address("  ").label, "Address");
    }

    #[test]
    fn the_shelf_says_what_waits() {
        assert_eq!(downloads(0).label, "Downloads");
        assert_eq!(downloads(2).label, "Downloads, 2 running");
        assert!(agents(true).label.ends_with("an agent needs you"));
        assert_eq!(account(None).label, "Sign in to tandem");
    }

    #[test]
    fn every_shelf_item_has_a_good_label() {
        let mut all: Vec<Access> = ToolbarButton::ALL
            .iter()
            .flat_map(|b| [true, false].into_iter().map(move |on| toolbar(*b, on, on)))
            .collect();
        all.extend([
            address("mail.example"),
            copy_url(),
            settings(),
            spaces("Work"),
            downloads(1),
            agents(false),
            account(Some("me@example.com")),
            update("0.3.0"),
        ]);
        for access in &all {
            assert_good_label(access);
        }
    }
}
