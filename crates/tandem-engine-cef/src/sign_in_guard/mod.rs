//! Loads a page an agent scripted again when the human is about to sign in there.
//!
//! A script an agent ran stays in its document. Loading every such document again when
//! the human takes the tab would lose work, so most are left alone, and this watches
//! them. When a sign-in field takes focus while the human has the tab, input to it is
//! ignored at once and the page loads again. Nothing typed reaches the old document.
//! See ADR 0073, decision 6.
//!
//! - The renderer (`renderer`) keeps which documents an agent scripted, by their V8
//!   context, so one that comes back from the back/forward cache still counts. It hears
//!   of focus from Chromium, not from a listener in the page, so no script can hide it.
//! - The browser process (`browser`) decides. An agent's own focus does nothing. A
//!   scripted page that can reach the focused one through openers loads again too.
//!
//! A renderer with no scripted document does nothing at all.

#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) mod browser;
#[cfg(feature = "cef")]
pub(crate) mod renderer;

/// Process message to a main frame: an agent's script runs in its document.
const SCRIPTED_MESSAGE: &str = "tandem.guard.scripted";

/// Process message to a main frame: look whether a sign-in field has focus already.
const LOOK_MESSAGE: &str = "tandem.guard.look";

/// Process message from a frame whose sign-in field took focus. Its arguments are the
/// IDs of the browsers in this renderer that show a scripted document.
const FOCUSED_MESSAGE: &str = "tandem.guard.focused";

/// Whether a field is part of a sign-in: a password field, or one whose `autocomplete`
/// says username, password or one-time code. The rule `agent::fresh` asks pages by.
fn is_sign_in(password: bool, autocomplete: &str) -> bool {
    password
        || autocomplete.split_ascii_whitespace().any(|token| {
            [
                "username",
                "current-password",
                "new-password",
                "one-time-code",
            ]
            .iter()
            .any(|known| token.eq_ignore_ascii_case(known))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_fields_are_told_from_others() {
        assert!(is_sign_in(true, ""));
        assert!(is_sign_in(false, "section-a Username webauthn"));
        assert!(is_sign_in(false, "one-time-code"));
        assert!(!is_sign_in(false, "email"));
        assert!(!is_sign_in(false, "usernames"));
        assert!(!is_sign_in(false, ""));
    }
}
