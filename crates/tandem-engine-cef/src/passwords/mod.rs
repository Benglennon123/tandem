//! Saved passwords, through Chromium's own password manager. See ADR 0070.
//!
//! Chromium's password manager already runs in every Alloy tab. It finds login
//! forms, matches saved logins to the site, fills and offers to save. CEF patch 0008
//! hands its save prompt to tandem, which draws it in the chrome, and lets tandem add
//! imported logins to the profile's store. The store is Chromium's `Login Data` in
//! the CEF profile, encrypted with the key Chromium keeps in the Keychain.
//!
//! The password manager is on only in the human's tabs. A tab starts with it off,
//! [`watch`] turns it on in a human tab as it arrives, and [`hold`] turns it off
//! while an agent drives the tab. Agents' own tabs never turn it on.
//!
//! Each human tab gets a message observer for the save offers. It never attaches a
//! DevTools session: the `Tandem.*` methods are answered inside CEF.

mod wire;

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
    /// The page the login was saved on.
    pub url: String,
    /// Chromium's signon realm, such as `https://example.com/`.
    pub signon_realm: String,
    /// The username, which may be empty.
    pub username: String,
    /// The password. Wiped when dropped.
    pub password: Zeroizing<String>,
}

impl fmt::Debug for ImportedLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImportedLogin")
            .field("signon_realm", &self.signon_realm)
            .field("password", &"<hidden>")
            .finish_non_exhaustive()
    }
}

#[cfg(feature = "cef")]
mod live;

#[cfg(feature = "cef")]
pub use live::{add_logins, answer};
#[cfg(feature = "cef")]
pub(crate) use live::{forget, hold, watch};
