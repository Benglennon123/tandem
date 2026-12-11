//! What tandem says when it starts without the key that opens the human's sign-ins.
//!
//! The key is Chromium's, in the Keychain. Starting without it signs the human out of
//! their sites, so tandem says so before it opens anything. See ADR 0073. The app shows
//! these in a native alert, since no window exists yet.

/// One message and its two buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyNotice {
    /// One line, in bold.
    pub title: &'static str,
    /// The body.
    pub message: String,
    /// The button that goes on.
    pub go_on: &'static str,
    /// Whether going on costs the human something. Return then presses Quit instead.
    pub costs: bool,
}

/// The button that leaves everything as it is.
pub const QUIT: &str = "Quit";

/// The key is there, or may be, but macOS does not hand it over.
#[must_use]
pub fn unreachable() -> KeyNotice {
    KeyNotice {
        title: "tandem can't reach its key",
        message: "macOS isn't handing over the key that keeps you signed in to your \
                  sites.\n\n\
                  Nothing was lost. If trying again doesn't help, restart your Mac."
            .to_owned(),
        go_on: "Try again",
        costs: false,
    }
}

/// The key is gone, and the profile has data only it opens. `passwords` is whether
/// tandem saves passwords, which need importing again.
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
            "That key keeps you signed in to your sites. It stays on the Mac that \
             made it, so this is normal on a new one.\n\n\
             With a new key, you'll need to {cost}. \
             Your tabs, bookmarks and history stay.\n\n\
             If you quit, nothing changes."
        ),
        go_on: "Use a new key",
        costs: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreachable_key_says_nothing_was_lost() {
        let notice = unreachable();
        assert!(notice.message.contains("Nothing was lost"));
        assert_eq!(notice.go_on, "Try again");
        assert!(!notice.costs);
    }

    #[test]
    fn a_lost_key_says_what_going_on_costs() {
        let notice = lost(false);
        assert!(notice.message.contains("sign in to your sites again. "));
        assert!(!notice.message.contains("password"));
        assert!(notice.costs);
        assert!(lost(true).message.contains("import your passwords again"));
    }

    #[test]
    fn the_copy_is_calm() {
        for notice in [unreachable(), lost(false), lost(true)] {
            let all = format!("{} {} {}", notice.title, notice.message, notice.go_on);
            assert!(!all.contains(['!', '\u{2014}']), "{all}");
            assert!(!all.contains("  "), "{all}");
        }
    }
}
