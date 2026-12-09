//! The card a tab shows when the password manager offers to save the login the
//! human just used. See ADR 0073.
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
    let username = shown(username);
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

/// The most of a username the card shows.
const USERNAME_MAX: usize = 64;

/// A username as the card shows it. The page chose it, so it is kept to one short
/// line: no control characters, and cut with an ellipsis past [`USERNAME_MAX`].
fn shown(username: &str) -> String {
    let mut clean = username.chars().filter(|c| !c.is_control());
    let mut out: String = clean.by_ref().take(USERNAME_MAX).collect();
    if clean.next().is_some() {
        out.push('\u{2026}');
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_username_stays_one_short_line() {
        let long = format!("ann\n{}", "x".repeat(200));
        let card = copy("https://example.com", &long, false);
        assert!(!card.message.contains('\n'));
        assert!(card.message.starts_with("For annxxx"));
        assert!(card.message.contains("\u{2026}. tandem fills it in"));
        assert!(card.message.chars().count() < 120);
        let blank = copy("https://example.com", "\u{7}\n", false);
        assert_eq!(blank.message, "tandem fills it in next time you sign in.");
    }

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
