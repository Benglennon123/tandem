//! Saved passwords, through Chromium's own password manager. See ADR 0073.
//!
//! Chromium's password manager already runs in every Alloy tab. It finds login
//! forms, matches saved logins to the site, fills and offers to save. CEF patch 0012
//! hands its save prompt to tandem, which draws it in the chrome, and lets tandem add
//! imported logins to the profile's store. The store is Chromium's `Login Data` in
//! the CEF profile, encrypted with the key Chromium keeps in the Keychain.
//!
//! The password manager is on only in the human's tabs. A tab starts with it off,
//! [`arrived`] turns it on in a human tab as it arrives, and [`follow_owner`] turns it off
//! while an agent drives the tab. Turning it off also takes back, inside CEF, every
//! login and filled value the tab's pages already hold, so an agent that takes a tab
//! finds no password in it. A tab an agent opened turns it on only once the agent
//! gives the tab to the human.
//!
//! Each human tab gets a message observer for the save offers. It never attaches a
//! DevTools session: the `Tandem.*` methods are answered inside CEF. A CEF without the
//! patch answers the first call with an error, and tandem then sends it nothing more:
//! no call that would open a DevTools session, and never a login.

mod book_wire;
mod wire;

/// Whether tandem fills, saves and imports passwords at all. Off in every build unless
/// `TANDEM_PASSWORDS=1`, until the human turns them on. The one place
/// that decides: the app reads it too, to hide the import.
///
/// To ship passwords, make this `crate::keychain::real() || PASSWORDS.is_on()`, never
/// on for all: without the real key a saved password is encrypted with a constant
/// anyone can derive. See [`crate::keychain`] and ADR 0073.
#[must_use]
pub fn enabled() -> bool {
    tandem_core::flags::PASSWORDS.is_on()
}

use std::fmt;

use zeroize::Zeroizing;

/// The password manager wants to save or update a login the human just used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveOffer {
    /// Names this offer in [`answer`].
    pub offer: i32,
    /// The site, such as `https://example.com`.
    pub origin: String,
    /// The username, which may be empty.
    pub username: String,
    /// A new password for a login already saved, not a new login.
    pub update: bool,
}

/// The human's answer to a [`SaveOffer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveAnswer {
    /// Save it.
    Save,
    /// Never save on this site. For an update, keep the old password.
    Never,
    /// Not this time.
    NotNow,
}

/// A login to add to tandem's store, from another browser.
pub struct ImportedLogin {
    /// The page the login was saved on. Chromium files the login under its site.
    pub url: String,
    /// The username, which may be empty.
    pub username: String,
    /// The password. Wiped when dropped.
    pub password: Zeroizing<String>,
}

impl fmt::Debug for ImportedLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportedLogin")
            .field("url", &self.url)
            .field("password", &"<hidden>")
            .finish_non_exhaustive()
    }
}

/// What the store did with an import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Added {
    /// Logins the store took.
    pub added: usize,
    /// Logins it already held for the same site and username, left as they were.
    pub skipped: usize,
}

/// The logins and never-saved sites of the store. Carries no password.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Listing {
    /// Every saved login.
    pub logins: Vec<SavedLogin>,
    /// Every site the human chose never to save on.
    pub never: Vec<NeverSaved>,
}

/// One saved login, without its password.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct SavedLogin {
    /// Names it in calls to the [`Book`] that listed it.
    pub id: i32,
    /// Its site, such as `https://example.com`.
    pub origin: String,
    /// The username, which may be empty.
    pub username: String,
}

/// A site the password manager never offers to save on.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct NeverSaved {
    /// Names it in [`Book::unblock`].
    pub realm: String,
    /// The site, such as `https://example.com`.
    pub origin: String,
}

#[cfg(feature = "cef")]
mod book;
#[cfg(feature = "cef")]
mod carrier;
#[cfg(feature = "cef")]
mod live;

#[cfg(feature = "cef")]
pub use book::{Book, BookError};
#[cfg(feature = "cef")]
pub use live::{add_logins, answer};

#[cfg(feature = "cef")]
pub(crate) use live::{arrived, follow_owner, forget};

#[cfg(test)]
mod tests {
    use tandem_core::flags::{PASSWORDS, Unset};

    /// On by default would keep real passwords under the mock keychain's constant.
    /// See [`super::enabled`] for how to ship them.
    #[test]
    fn the_flag_leaves_passwords_off_unless_set() {
        assert_eq!(PASSWORDS.unset, Unset::Off);
    }
}
