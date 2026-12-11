//! What tandem says when it starts without the key that opens the human's sign-ins.
//!
//! The key is Chromium's, in the Keychain. Starting without it signs the human out of
//! their sites, so tandem says so before it opens anything. See ADR 0073. The app shows
//! these in a native alert, since no window exists yet.

/// A button of a [`KeyNotice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyButton {
    /// Look the key up again. Costs nothing.
    TryAgain,
    /// Start with a new key. The human signs in to their sites again.
    NewKey,
    /// Leave everything as it is.
    Quit,
}

impl KeyButton {
    /// The button's title.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::TryAgain => "Try again",
            Self::NewKey => "Use a new key",
            Self::Quit => "Quit",
        }
    }
}

/// One message and its buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyNotice {
    /// One line, in bold.
    pub title: &'static str,
    /// The body.
    pub message: String,
    /// The buttons, the one Return presses first. Escape presses [`KeyButton::Quit`].
    /// None that costs the human anything is first.
    pub buttons: &'static [KeyButton],
}

/// The key is there, or may be, but macOS does not hand it over.
#[must_use]
pub fn unreachable() -> KeyNotice {
    KeyNotice {
        title: "tandem can't reach its key",
        message: "macOS isn't handing over the key that keeps you signed in to your \
                  sites.\n\n\
                  Nothing was lost. If trying again doesn't help, restart your Mac."
            .to_owned(),
        buttons: &[KeyButton::TryAgain, KeyButton::Quit],
    }
}

/// The key is not on this Mac, and the profile has data only it opens. It may still
/// be on its way through iCloud Keychain. `passwords` is whether tandem saves
/// passwords, which need importing again.
#[must_use]
pub fn lost(passwords: bool) -> KeyNotice {
    let cost = if passwords {
        "sign in to your sites again and import your passwords again"
    } else {
        "sign in to your sites again"
    };
    KeyNotice {
        title: "tandem's key isn't on this Mac",
        message: format!(
            "That key keeps you signed in to your sites. If iCloud Keychain is on, it \
             may take a moment to arrive from your other Mac. Then try again.\n\n\
             With a new key, you'll need to {cost}. \
             Your tabs, bookmarks and history stay.\n\n\
             If you quit, nothing changes."
        ),
        buttons: &[KeyButton::TryAgain, KeyButton::NewKey, KeyButton::Quit],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreachable_key_says_nothing_was_lost() {
        let notice = unreachable();
        assert!(notice.message.contains("Nothing was lost"));
        assert_eq!(notice.buttons, [KeyButton::TryAgain, KeyButton::Quit]);
    }

    #[test]
    fn a_lost_key_says_what_going_on_costs() {
        let notice = lost(false);
        assert!(notice.message.contains("sign in to your sites again. "));
        assert!(!notice.message.contains("password"));
        assert!(lost(true).message.contains("import your passwords again"));
    }

    #[test]
    fn a_lost_key_may_still_be_on_its_way() {
        let notice = lost(false);
        assert!(notice.message.contains("iCloud Keychain"));
        assert!(notice.message.contains("try again"));
        assert_eq!(
            notice.buttons,
            [KeyButton::TryAgain, KeyButton::NewKey, KeyButton::Quit]
        );
    }

    #[test]
    fn return_never_costs_anything_and_quit_is_always_there() {
        for notice in [unreachable(), lost(false), lost(true)] {
            assert_eq!(notice.buttons.first(), Some(&KeyButton::TryAgain));
            assert_eq!(notice.buttons.last(), Some(&KeyButton::Quit));
        }
    }

    #[test]
    fn the_copy_is_calm() {
        for notice in [unreachable(), lost(false), lost(true)] {
            let titles: Vec<_> = notice.buttons.iter().map(|b| b.title()).collect();
            let all = format!("{} {} {}", notice.title, notice.message, titles.join(" "));
            assert!(!all.contains(['!', '\u{2014}']), "{all}");
            assert!(!all.contains("  "), "{all}");
        }
    }
}
