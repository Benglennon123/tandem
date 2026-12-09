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

mod wire;

/// Whether tandem fills, saves and imports passwords at all. On in a build that
/// keeps Chromium's key in the Keychain. Anywhere else the store's key is a constant
/// anyone can derive, and a real password must not be kept under it, so passwords
/// are off unless `TANDEM_PASSWORDS` is set, for development with made-up logins.
/// Read by the app too, to hide the import. See [`crate::keychain`] and ADR 0073.
#[must_use]
pub fn enabled() -> bool {
    crate::keychain::real() || tandem_core::flags::PASSWORDS.is_on()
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

#[cfg(feature = "cef")]
mod carrier;
#[cfg(feature = "cef")]
mod live;

#[cfg(feature = "cef")]
pub use live::{add_logins, answer};

#[cfg(feature = "cef")]
pub(crate) use live::{arrived, follow_owner, forget};
