//! Where Chromium keeps the secret behind its cookie and password encryption.
//!
//! A build signed with a keychain access group keeps it in the Keychain, as the item
//! [`SERVICE`]. With CEF patch 0013 that is the data protection keychain, where only
//! tandem's own team can read it, on this Mac and on the human's other Macs. Any other
//! build, such as a dev build, cannot have such an item, so it runs Chromium on its mock
//! keychain: the secret is then a constant in Chromium's source, and what it encrypts
//! is not secret. Whether passwords are on is a separate switch,
//! [`crate::passwords::enabled`]. See ADR 0073.
//!
//! Chromium deletes the cookies it cannot decrypt, so it must not start while its key is
//! out of reach, or make a new key while the old one's data is still there. [`check`]
//! looks the key up before Chromium does, [`gate`] decides what that means, and
//! [`marker`] remembers that a profile's data is under the real key.
//!
//! Chromium makes its item for this Mac only, and reads it first. tandem then adds a
//! synchronizable copy, which iCloud Keychain carries to the human's other Macs, so a
//! move to a new Mac keeps their sign-ins. [`copies`] decides which copy to add.
#![cfg_attr(not(feature = "cef"), allow(dead_code))]

#[cfg(all(feature = "cef", target_os = "macos"))]
pub mod check;
mod copies;
pub mod gate;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod lookup;
mod marker;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod settle;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod test_key;

/// The Keychain item's service name. A build made with `TANDEM_KEY_TEST` names a test
/// item instead, so a check of a signed build never touches the human's key.
pub(crate) const SERVICE: &str = match option_env!("TANDEM_KEY_TEST") {
    Some(_) => TEST_SERVICE,
    None => "tandem Safe Storage",
};
/// The test item's service name.
pub(crate) const TEST_SERVICE: &str = "tandem key test";
/// The Keychain item's account name.
pub(crate) const ACCOUNT: &str = "tandem";
/// The Chromium switch that swaps the Keychain for a constant.
pub(crate) const MOCK_SWITCH: &str = "use-mock-keychain";

/// The entitlement that gives an app its keychain access groups. Only a build signed
/// with a provisioning profile that grants it can hold it.
#[cfg(all(feature = "cef", target_os = "macos"))]
const ENTITLEMENT: &str = "keychain-access-groups";

/// Whether this run keeps Chromium's secret in the Keychain. The signature alone
/// decides. Such a build takes no Chromium switch from its command line or from
/// `TANDEM_CHROMIUM_SWITCHES`, so nothing that launches it can open a debugging port on
/// the human's cookies and passwords or put them under the mock keychain's constant. See
/// [`crate::switches::from_env`]. Worked out once.
#[must_use]
pub fn real() -> bool {
    static REAL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REAL.get_or_init(|| {
        let real = entitled();
        #[cfg(feature = "cef")]
        tracing::info!(real, "keychain for chromium's key");
        real
    })
}

/// True if this process is signed with a keychain access group.
#[cfg(all(feature = "cef", target_os = "macos"))]
fn entitled() -> bool {
    use objc2_core_foundation::CFString;
    use objc2_security::SecTask;

    // SAFETY: SecTaskCreateFromSelf takes no input. A null allocator means the default.
    let Some(task) = (unsafe { SecTask::from_self(None) }) else {
        return false;
    };
    let key = CFString::from_static_str(ENTITLEMENT);
    // SAFETY: `key` is a valid CFString and a null error pointer is allowed.
    let value = unsafe { task.value_for_entitlement(&key, std::ptr::null_mut()) };
    value.is_some()
}

/// No entitlements to read without the engine.
#[cfg(not(all(feature = "cef", target_os = "macos")))]
fn entitled() -> bool {
    false
}
