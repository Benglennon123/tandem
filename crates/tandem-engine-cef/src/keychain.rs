//! Where Chromium keeps the secret behind its cookie and password encryption.
//!
//! A build signed with a keychain access group keeps it in the Keychain, as the item
//! [`SERVICE`]. With CEF patch 0013 that is the data protection keychain, where only
//! tandem's own team can read it. Any other build, such as a dev build, cannot have
//! such an item, so it runs Chromium on its mock keychain: the secret is then a
//! constant in Chromium's source, and what it encrypts is not secret. Saved passwords
//! stay off there. See ADR 0073.
#![cfg_attr(not(feature = "cef"), allow(dead_code))]

/// The Keychain item's service name.
pub(crate) const SERVICE: &str = "tandem Safe Storage";
/// The Keychain item's account name.
pub(crate) const ACCOUNT: &str = "tandem";
/// The Chromium switch that swaps the Keychain for a constant.
pub(crate) const MOCK_SWITCH: &str = "use-mock-keychain";

/// The entitlement that gives an app its keychain access groups. Only a build signed
/// with a provisioning profile that grants it can hold it.
#[cfg(all(feature = "cef", target_os = "macos"))]
const ENTITLEMENT: &str = "keychain-access-groups";

/// Whether this run keeps Chromium's secret in the Keychain. Worked out once.
#[must_use]
pub fn real() -> bool {
    static REAL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *REAL.get_or_init(|| {
        let real = decide(
            entitled(),
            std::env::args(),
            std::env::var(crate::switches::ENV).ok().as_deref(),
        );
        #[cfg(feature = "cef")]
        tracing::info!(real, "keychain for chromium's key");
        real
    })
}

/// A real key needs the entitlement, and nobody asking for the mock keychain: the
/// switch on the command line or in the extra switches would make Chromium use the
/// constant whatever tandem set, so the run counts as mock.
fn decide(entitled: bool, args: impl IntoIterator<Item = String>, extra: Option<&str>) -> bool {
    let asked = |word: &str| {
        word.strip_prefix("--")
            .is_some_and(|w| w == MOCK_SWITCH || w.starts_with("use-mock-keychain="))
    };
    entitled
        && !args.into_iter().any(|a| asked(&a))
        && !extra.is_some_and(|e| e.split_whitespace().any(asked))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| (*w).to_owned()).collect()
    }

    #[test]
    fn a_real_key_needs_the_entitlement() {
        assert!(decide(true, args(&["tandem-shell"]), None));
        assert!(!decide(false, args(&["tandem-shell"]), None));
    }

    #[test]
    fn asking_for_the_mock_keychain_wins() {
        assert!(!decide(
            true,
            args(&["tandem-shell", "--use-mock-keychain"]),
            None
        ));
        assert!(!decide(
            true,
            args(&["tandem-shell"]),
            Some("--show-fps-counter --use-mock-keychain")
        ));
        // Another switch that only starts the same way does not count.
        assert!(decide(
            true,
            args(&["tandem-shell", "--use-mock-keychains"]),
            Some("--show-fps-counter")
        ));
        assert!(decide(
            true,
            args(&["tandem-shell", "use-mock-keychain"]),
            None
        ));
    }
}
