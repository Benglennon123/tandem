//! The card a tab shows when the password manager offers to save the login the
//! human just used. See ADR 0070.
//!
//! Chromium's password manager decides when to offer. [`copy`] is what the card
//! says. The card itself is the prompt card, drawn by the app. It never shows a
//! password.

use crate::model::site_notices::{self, NoticeCopy};

/// The card for an offer on `origin`, for `username`, which may be empty. `update`
/// is a new password for a login already saved.
#[must_use]
pub fn copy(origin: &str, username: &str, update: bool) -> NoticeCopy {
    let site = site_notices::site_of(origin).unwrap_or_else(|| origin.to_owned());
    let title = if update {
        format!("Update your password for {site}?")
    } else {
        format!("Save your password for {site}?")
    };
    let message = if username.is_empty() {
        "tandem fills it in next time you sign in.".to_owned()
    } else {
        format!("For {username}. tandem fills it in next time you sign in.")
    };
    NoticeCopy {
        title,
        message,
        accept: if update { "Update" } else { "Save" },
        decline: Some("Not now"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_site_and_the_username() {
        let card = copy("https://accounts.example.com", "ann@example.com", false);
        assert_eq!(card.title, "Save your password for accounts.example.com?");
        assert!(card.message.starts_with("For ann@example.com."));
        assert_eq!(card.accept, "Save");
        assert_eq!(card.decline, Some("Not now"));
    }

    #[test]
    fn an_update_says_so() {
        let card = copy("https://example.com", "", true);
        assert_eq!(card.title, "Update your password for example.com?");
        assert_eq!(card.message, "tandem fills it in next time you sign in.");
        assert_eq!(card.accept, "Update");
    }

    #[test]
    fn copy_keeps_the_brand_rules() {
        for card in [
            copy("https://a.test", "ann", false),
            copy("https://a.test", "", true),
        ] {
            for text in [card.title.as_str(), card.message.as_str(), card.accept] {
                assert!(!text.contains('!'), "{text}");
            }
        }
    }
}
