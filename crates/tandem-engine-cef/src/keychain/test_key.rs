//! Deletes copies of the test key, so a check of a signed build can stage a new Mac.
//!
//! Only a build made with `TANDEM_KEY_TEST` names the test item, and only there does
//! `TANDEM_KEY_TEST_DROP` do anything. Every query names the test item's service, so
//! nothing here can reach the human's key. See `scripts/check/password-key-check.py`.

use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CFType};
use objc2_security::{
    SecItemDelete, kSecAttrAccount, kSecAttrService, kSecAttrSynchronizable,
    kSecAttrSynchronizableAny, kSecClass, kSecClassGenericPassword, kSecUseDataProtectionKeychain,
};
use tandem_core::flags::KEY_TEST_DROP;

use super::{ACCOUNT, SERVICE, TEST_SERVICE};

/// Deletes the copies `TANDEM_KEY_TEST_DROP` names: `this-mac` stages a new Mac whose
/// key arrived through iCloud, `all` one whose key never came. Call before the lookup.
pub(super) fn drop_copies() {
    if SERVICE != TEST_SERVICE {
        return;
    }
    let Some(which) = KEY_TEST_DROP.value() else {
        return;
    };
    let yes = CFBoolean::new(true);
    let no = CFBoolean::new(false);
    // SAFETY: a constant the Security framework exports.
    let any: &CFType = unsafe { kSecAttrSynchronizableAny };
    let synchronizable: &CFType = match which.trim() {
        "this-mac" => no,
        "all" => any,
        other => {
            tracing::warn!(other, "unknown TANDEM_KEY_TEST_DROP");
            return;
        }
    };
    let service = CFString::from_static_str(TEST_SERVICE);
    let account = CFString::from_static_str(ACCOUNT);
    // SAFETY: these are constants the Security framework exports.
    let (keys, values): ([&CFString; 5], [&CFType; 5]) = unsafe {
        (
            [
                kSecClass,
                kSecAttrService,
                kSecAttrAccount,
                kSecUseDataProtectionKeychain,
                kSecAttrSynchronizable,
            ],
            [
                kSecClassGenericPassword,
                &service,
                &account,
                yes,
                synchronizable,
            ],
        )
    };
    let query = CFDictionary::from_slices(&keys, &values);
    // SAFETY: the query holds the types each key asks for.
    let status = unsafe { SecItemDelete(query.as_opaque()) };
    tracing::info!(which, status, "dropped test key copies");
}
