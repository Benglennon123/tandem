//! Saved passwords read from another browser and decrypted, for the import into
//! tandem's own Chromium password store. See ADR 0073.
//!
//! Chrome, Arc and Brave keep Chromium's `Login Data`, encrypted with a key in the
//! login keychain, so reading it shows the macOS prompt. Firefox and Zen keep
//! `logins.json`, encrypted with a key in the profile's own `key4.db`, so reading it
//! shows no prompt. A profile with a primary password is not read. Safari's passwords
//! already live in iCloud Keychain.
//!
//! Every password stays in a [`Zeroizing`] buffer, wiped when dropped. Nothing here
//! logs, writes or sends one. Every store is opened read only, in place.

mod chromium;
mod files;
mod keychain;
mod nss;
mod os_crypt;

use std::fmt;
use std::path::Path;

use zeroize::Zeroizing;

use crate::{ImportError, Source};
pub use keychain::{Keychain, SafeStorage};

/// One saved login, password included.
pub struct SavedPassword {
    /// The page the login was saved on, such as `https://example.com/login`. The
    /// login belongs to its site.
    pub url: String,
    /// The username, which may be empty.
    pub username: String,
    /// The password. Wiped when dropped.
    pub password: Zeroizing<String>,
}

impl fmt::Debug for SavedPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SavedPassword")
            .field("url", &self.url)
            .field("password", &"<hidden>")
            .finish_non_exhaustive()
    }
}

/// What a password import read from one browser.
#[derive(Debug, Default)]
pub struct PasswordImport {
    /// The logins, without duplicates across profiles and stores.
    pub passwords: Vec<SavedPassword>,
    /// Logins that did not decrypt, or sit in a profile with a primary password next
    /// to one without. Counted, never logged.
    pub unreadable: usize,
}

/// A login read from one store or profile, before the same login in another is
/// weighed against it.
pub(crate) struct Candidate {
    /// The site it belongs to, such as `https://example.com/`.
    pub(crate) site: String,
    /// When the other browser last used it. Any scale, as long as one browser keeps
    /// to it.
    pub(crate) used: i64,
    /// The login.
    pub(crate) login: SavedPassword,
}

/// One login per site and username: the one used last, wherever it was kept. A
/// browser can hold the same login in several profiles or stores, with an old
/// password in one of them.
pub(crate) fn newest(mut candidates: Vec<Candidate>) -> Vec<SavedPassword> {
    candidates.sort_by_key(|c| std::cmp::Reverse(c.used));
    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .filter(|c| seen.insert((c.site.clone(), c.login.username.clone())))
        .map(|c| c.login)
        .collect()
}

/// Whether tandem can import `source`'s passwords.
#[must_use]
pub fn can_import_passwords(source: Source) -> bool {
    !matches!(source, Source::Safari)
}

/// Whether importing `source`'s passwords reads its key from the login keychain,
/// which shows the macOS prompt for the Mac's password.
#[must_use]
pub fn passwords_need_keychain(source: Source) -> bool {
    keychain::item(source).is_some()
}

/// Reads and decrypts every saved password `source` holds, for the home folder `home`.
/// For a Chromium browser it asks `storage` for the browser's secret once, which shows
/// the macOS prompt when `storage` is the real [`Keychain`]. Firefox and Zen need no
/// secret from outside the profile.
///
/// # Errors
///
/// [`ImportError::PasswordsUnsupported`] for a browser not supported,
/// [`ImportError::NotFound`] when it is not installed, the [`SafeStorage`] errors,
/// [`ImportError::PrimaryPassword`] when a Firefox or Zen profile has one and nothing
/// else could be read, and [`ImportError::Logins`] when a store cannot be read.
pub fn read_passwords(
    source: Source,
    home: &Path,
    storage: &dyn SafeStorage,
) -> Result<PasswordImport, ImportError> {
    if !can_import_passwords(source) {
        return Err(ImportError::PasswordsUnsupported(source));
    }
    if !source.is_present(home) {
        return Err(ImportError::NotFound(source));
    }
    let mut found = PasswordImport::default();
    match source {
        Source::Chrome | Source::Arc | Source::Brave => {
            chromium::read(source, home, storage, &mut found)?;
        }
        Source::Zen | Source::Firefox => nss::read(source, home, &mut found)?,
        Source::Safari => return Err(ImportError::PasswordsUnsupported(source)),
    }
    tracing::info!(
        browser = source.key(),
        passwords = found.passwords.len(),
        unreadable = found.unreadable,
        "read saved passwords"
    );
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No keychain at all.
    struct Never;

    impl SafeStorage for Never {
        fn secret(&self, source: Source) -> Result<Zeroizing<Vec<u8>>, ImportError> {
            Err(ImportError::KeychainMissing(source))
        }
    }

    #[test]
    fn safari_is_never_imported() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        assert!(!can_import_passwords(Source::Safari));
        let refused = read_passwords(Source::Safari, home.path(), &Never);
        assert!(matches!(
            refused,
            Err(ImportError::PasswordsUnsupported(Source::Safari))
        ));
    }

    #[test]
    fn only_chromium_browsers_read_the_keychain() {
        for source in [Source::Chrome, Source::Arc, Source::Brave] {
            assert!(can_import_passwords(source) && passwords_need_keychain(source));
        }
        for source in [Source::Zen, Source::Firefox] {
            assert!(can_import_passwords(source) && !passwords_need_keychain(source));
        }
    }

    #[test]
    fn debug_never_shows_the_password() {
        let login = SavedPassword {
            url: "https://a.test/login".into(),
            username: "ann".into(),
            password: Zeroizing::new("hunter2".into()),
        };
        assert!(!format!("{login:?}").contains("hunter2"));
    }
}
