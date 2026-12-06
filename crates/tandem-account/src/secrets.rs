//! Where the refresh token lives: the login Keychain on macOS.
//!
//! The refresh token is the one long-lived secret. It never goes in the profile,
//! settings or logs. Each profile keeps its own, so dev profiles never share one.

use crate::Result;

/// Keeps the refresh token.
pub trait Secrets {
    /// The kept refresh token, if any.
    ///
    /// # Errors
    ///
    /// [`crate::AccountError::Keychain`] when the store cannot be read.
    fn load(&self) -> Result<Option<String>>;

    /// Keeps `token`, replacing any before it.
    ///
    /// # Errors
    ///
    /// [`crate::AccountError::Keychain`] when the store cannot be written.
    fn save(&self, token: &str) -> Result<()>;

    /// Forgets the token. Forgetting nothing is fine.
    ///
    /// # Errors
    ///
    /// [`crate::AccountError::Keychain`] when the store cannot be written.
    fn clear(&self) -> Result<()>;
}

/// The Keychain item service for the tandem account.
pub const SERVICE: &str = "tandem account";

/// The refresh token in the login Keychain, one item per profile.
#[cfg(target_os = "macos")]
#[derive(Debug, Clone)]
pub struct Keychain {
    account: String,
}

#[cfg(target_os = "macos")]
impl Keychain {
    /// The item for the profile at `profile_key`, such as the profile directory's path.
    #[must_use]
    pub fn for_profile(profile_key: &str) -> Self {
        Self {
            account: profile_key.to_owned(),
        }
    }
}

#[cfg(target_os = "macos")]
impl Secrets for Keychain {
    fn load(&self) -> Result<Option<String>> {
        use security_framework::passwords::get_generic_password;
        match get_generic_password(SERVICE, &self.account) {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|e| crate::AccountError::Keychain(e.to_string())),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(None),
            Err(e) => Err(crate::AccountError::Keychain(e.to_string())),
        }
    }

    fn save(&self, token: &str) -> Result<()> {
        security_framework::passwords::set_generic_password(
            SERVICE,
            &self.account,
            token.as_bytes(),
        )
        .map_err(|e| crate::AccountError::Keychain(e.to_string()))
    }

    fn clear(&self) -> Result<()> {
        match security_framework::passwords::delete_generic_password(SERVICE, &self.account) {
            Ok(()) => Ok(()),
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => Ok(()),
            Err(e) => Err(crate::AccountError::Keychain(e.to_string())),
        }
    }
}

/// `errSecItemNotFound`.
#[cfg(target_os = "macos")]
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;

/// A store in memory, for tests.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct InMemory(std::sync::Mutex<Option<String>>);

#[cfg(test)]
impl InMemory {
    fn slot(&self) -> std::sync::MutexGuard<'_, Option<String>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[cfg(test)]
impl Secrets for InMemory {
    fn load(&self) -> Result<Option<String>> {
        Ok(self.slot().clone())
    }

    fn save(&self, token: &str) -> Result<()> {
        *self.slot() = Some(token.to_owned());
        Ok(())
    }

    fn clear(&self) -> Result<()> {
        *self.slot() = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_memory_round_trips() {
        let store = InMemory::default();
        assert_eq!(store.load().expect("load"), None);
        store.save("rt").expect("save");
        assert_eq!(store.load().expect("load").as_deref(), Some("rt"));
        store.clear().expect("clear");
        store.clear().expect("clear twice");
        assert_eq!(store.load().expect("load"), None);
    }
}
