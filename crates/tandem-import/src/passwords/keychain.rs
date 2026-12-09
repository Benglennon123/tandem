//! The Safe Storage secret each Chromium browser keeps in the login keychain.
//!
//! Reading it shows the macOS prompt for the Mac's password, so it happens only after
//! the human chooses to import. Tests use their own [`SafeStorage`].

use zeroize::Zeroizing;

use crate::{ImportError, Source};

/// Where a browser's Safe Storage secret comes from.
pub trait SafeStorage {
    /// The secret for `source`.
    ///
    /// # Errors
    ///
    /// [`ImportError::KeychainDenied`] when the human declines the prompt,
    /// [`ImportError::KeychainMissing`] when the browser has no item, and
    /// [`ImportError::Keychain`] for anything else.
    fn secret(&self, source: Source) -> Result<Zeroizing<Vec<u8>>, ImportError>;
}

/// The keychain item for a Chromium browser: service and account. Chromium names it
/// `<Product> Safe Storage`. Chrome's is checked on a real Mac. Arc's and Brave's
/// follow the same convention and are not yet checked.
#[must_use]
pub(crate) fn item(source: Source) -> Option<(&'static str, &'static str)> {
    match source {
        Source::Chrome => Some(("Chrome Safe Storage", "Chrome")),
        Source::Arc => Some(("Arc Safe Storage", "Arc")),
        Source::Brave => Some(("Brave Safe Storage", "Brave")),
        Source::Safari | Source::Zen | Source::Firefox => None,
    }
}

/// The login keychain, through Keychain Services. Off macOS there is none, and every
/// browser's item is missing.
#[derive(Debug, Clone, Copy, Default)]
pub struct Keychain;

/// `errSecUserCanceled`.
#[cfg(target_os = "macos")]
const ERR_SEC_USER_CANCELED: i32 = -128;
/// `errSecAuthFailed`, also what a denied prompt returns.
#[cfg(target_os = "macos")]
const ERR_SEC_AUTH_FAILED: i32 = -25293;
/// `errSecItemNotFound`.
#[cfg(target_os = "macos")]
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

impl SafeStorage for Keychain {
    #[cfg(not(target_os = "macos"))]
    fn secret(&self, source: Source) -> Result<Zeroizing<Vec<u8>>, ImportError> {
        item(source).ok_or(ImportError::PasswordsUnsupported(source))?;
        Err(ImportError::KeychainMissing(source))
    }

    #[cfg(target_os = "macos")]
    fn secret(&self, source: Source) -> Result<Zeroizing<Vec<u8>>, ImportError> {
        let (service, account) = item(source).ok_or(ImportError::PasswordsUnsupported(source))?;
        match security_framework::passwords::get_generic_password(service, account) {
            Ok(bytes) => Ok(Zeroizing::new(bytes)),
            Err(e) if matches!(e.code(), ERR_SEC_USER_CANCELED | ERR_SEC_AUTH_FAILED) => {
                Err(ImportError::KeychainDenied(source))
            }
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => {
                Err(ImportError::KeychainMissing(source))
            }
            Err(e) => Err(ImportError::Keychain {
                browser: source,
                code: e.code(),
            }),
        }
    }
}
