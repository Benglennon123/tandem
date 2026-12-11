//! The card a tab shows when the password manager offers to save the login the
//! human just used. See ADR 0073.
//!
//! Chromium's password manager decides when to offer. [`copy`] is what the card
//! says. The card itself is the prompt card, drawn by the app. It never shows a
//! password.

use crate::model::passwords::DOTS;
use crate::model::site_notices;

/// What the card says and offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveCopy {
    /// The question.
    pub title: &'static str,
    /// The site, then the username and dots for the password.
    pub message: String,
    /// The letter in place of the site's icon.
    pub letter: String,
    /// The filled button.
    pub accept: &'static str,
    /// The button that leaves it for now.
    pub decline: &'static str,
    /// The button that stops tandem asking on this site. `None` for an update, where the
    /// site already has a login. Settings > Passwords takes it back.
    pub never: Option<&'static str>,
}

/// The card for an offer on `origin`, for `username`, which may be empty. `update`
/// is a new password for a login already saved.
#[must_use]
pub fn copy(origin: &str, username: &str, update: bool) -> SaveCopy {
    let site = site_notices::site_of(origin).unwrap_or_else(|| origin.to_owned());
    let username = shown(username);
    let login = if username.is_empty() {
        DOTS.to_owned()
    } else {
        format!("{username}  {DOTS}")
    };
    SaveCopy {
        title: if update {
            "Update this password?"
        } else {
            "Save this password?"
        },
        letter: letter(&site),
        message: format!("{site}\n{login}"),
        accept: if update { "Update" } else { "Save" },
        decline: "Not now",
        never: (!update).then_some("Never here"),
    }
}

/// The letter that stands in for the icon of `site`, a host.
#[must_use]
pub(crate) fn letter(site: &str) -> String {
    site.trim_start_matches("http://")
        .trim_start_matches("www.")
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default()
}

/// The most of a username the card shows.
const USERNAME_MAX: usize = 64;

/// A username as the card shows it. The page chose it, so it is kept to one short
/// line: no control characters, and cut with an ellipsis past [`USERNAME_MAX`].
pub(crate) fn shown(username: &str) -> String {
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
        assert_eq!(card.message.lines().count(), 2);
        assert!(card.message.contains("\nannxxx"));
        assert!(card.message.chars().count() < 100);
        let blank = copy("https://example.com", "\u{7}\n", false);
        assert_eq!(blank.message, format!("example.com\n{DOTS}"));
    }

    #[test]
    fn names_the_site_and_the_username() {
        let card = copy("https://accounts.example.com", "ann@example.com", false);
        assert_eq!(card.title, "Save this password?");
        assert!(
            card.message
                .starts_with("accounts.example.com\nann@example.com")
        );
        assert_eq!((card.accept, card.letter.as_str()), ("Save", "A"));
        assert_eq!(card.never, Some("Never here"));
    }

    #[test]
    fn an_update_says_so_and_never_blocks_the_site() {
        let card = copy("https://example.com", "", true);
        assert_eq!(card.title, "Update this password?");
        assert_eq!((card.accept, card.never), ("Update", None));
    }
}
