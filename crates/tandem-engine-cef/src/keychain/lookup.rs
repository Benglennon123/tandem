//! Asks macOS for Chromium's key the way Chromium will, and adds copies of it.

use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFRetained, CFString, CFType};
use objc2_security::{
    SecItemAdd, SecItemCopyMatching, errSecItemNotFound, errSecSuccess, kSecAttrAccessible,
    kSecAttrAccessibleAfterFirstUnlock, kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
    kSecAttrAccount, kSecAttrService, kSecAttrSynchronizable, kSecAttrSynchronizableAny, kSecClass,
    kSecClassGenericPassword, kSecMatchLimit, kSecMatchLimitOne, kSecReturnData,
    kSecUseAuthenticationUI, kSecUseDataProtectionKeychain, kSecValueData,
};
// The replacement needs LocalAuthentication loaded at every launch.
#[allow(deprecated)]
use objc2_security::kSecUseAuthenticationUIFail;
use zeroize::Zeroizing;

use super::copies::{Copy, Where};
use super::gate::Lookup;
use super::{ACCOUNT, SERVICE};

/// The key's value. Wiped when dropped.
pub(super) type Value = Zeroizing<Vec<u8>>;

/// Looks the key up once, as Chromium will. May block on macOS's keychain service, so
/// never call it on the main thread while something waits to be drawn.
///
/// The queries are the ones Chromium makes with CEF patch 0013 (`FindGenericPassword`
/// in `crypto/apple/keychain_v2.mm`): same service, account and keychain, first for
/// this Mac's own item, then for any, which takes in the copy iCloud Keychain brought.
/// Like it, they name no access group, so macOS searches the groups the app is signed
/// with.
///
/// It asks for the value. The data protection keychain encrypts an item's attributes and
/// its value under different keys, so finding the attributes does not prove the value
/// opens, and the value is what Chromium needs. It is dropped here, unread but for its
/// length: Chromium takes an empty one for a failure too.
///
/// An item there has no access list, so macOS has nothing to prompt about. The queries
/// also say to fail rather than show anything.
pub(super) fn lookup() -> Lookup {
    let found = match find(Where::ThisMac) {
        Copy::Missing => find_any(),
        found => found,
    };
    match found {
        Copy::Held(_) => Lookup::Found,
        Copy::Missing => Lookup::Missing,
        Copy::Unreadable(status) => Lookup::Failed(status),
    }
}

/// Looks up the copy kept `at` one place.
pub(super) fn find(at: Where) -> Copy<Value> {
    copy_matching(CFBoolean::new(at == Where::ICloud))
}

/// Looks up either copy, as Chromium's second query does.
fn find_any() -> Copy<Value> {
    // SAFETY: a constant the Security framework exports.
    copy_matching(unsafe { kSecAttrSynchronizableAny })
}

/// One `SecItemCopyMatching` for the key, with `synchronizable` as the value of
/// `kSecAttrSynchronizable`.
fn copy_matching(synchronizable: &CFType) -> Copy<Value> {
    let service = CFString::from_static_str(SERVICE);
    let account = CFString::from_static_str(ACCOUNT);
    let yes = CFBoolean::new(true);
    #[allow(deprecated)]
    // SAFETY: these are constants the Security framework exports.
    let (keys, values): ([&CFString; 8], [&CFType; 8]) = unsafe {
        (
            [
                kSecClass,
                kSecAttrService,
                kSecAttrAccount,
                kSecMatchLimit,
                kSecReturnData,
                kSecUseDataProtectionKeychain,
                kSecAttrSynchronizable,
                kSecUseAuthenticationUI,
            ],
            [
                kSecClassGenericPassword,
                &service,
                &account,
                kSecMatchLimitOne,
                yes,
                yes,
                synchronizable,
                kSecUseAuthenticationUIFail,
            ],
        )
    };
    let query = CFDictionary::from_slices(&keys, &values);
    let mut result: *const CFType = std::ptr::null();
    // SAFETY: the query holds the types each key asks for, and `result` is a valid
    // place for one reference.
    let status = unsafe { SecItemCopyMatching(query.as_opaque(), &mut result) };
    // SAFETY: a result that is not null is ours to release, as the name's Copy says.
    let value = std::ptr::NonNull::new(result.cast_mut())
        .map(|value| unsafe { CFRetained::from_raw(value) });
    #[allow(non_upper_case_globals)]
    match status {
        errSecSuccess => match value.and_then(|v| v.downcast::<CFData>().ok()) {
            Some(data) if !data.is_empty() => Copy::Held(Zeroizing::new(data.to_vec())),
            _ => Copy::Unreadable(status),
        },
        errSecItemNotFound => Copy::Missing,
        _ => Copy::Unreadable(status),
    }
}

/// Adds a copy of the key `at` one place, with `value`. Returns macOS's status.
///
/// This Mac's copy is made as Chromium makes its item. The iCloud copy differs only in
/// being synchronizable, which also needs an accessibility class without
/// `ThisDeviceOnly`. Neither names an access group, so both land in the app's first, as
/// Chromium's does.
pub(super) fn add(at: Where, value: &[u8]) -> i32 {
    let service = CFString::from_static_str(SERVICE);
    let account = CFString::from_static_str(ACCOUNT);
    let data = CFData::from_bytes(value);
    let yes = CFBoolean::new(true);
    let synchronizable = CFBoolean::new(at == Where::ICloud);
    // SAFETY: these are constants the Security framework exports.
    let (keys, values): ([&CFString; 7], [&CFType; 7]) = unsafe {
        let accessible = match at {
            Where::ThisMac => kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            Where::ICloud => kSecAttrAccessibleAfterFirstUnlock,
        };
        (
            [
                kSecClass,
                kSecAttrService,
                kSecAttrAccount,
                kSecValueData,
                kSecUseDataProtectionKeychain,
                kSecAttrSynchronizable,
                kSecAttrAccessible,
            ],
            [
                kSecClassGenericPassword,
                &service,
                &account,
                &data,
                yes,
                synchronizable,
                accessible,
            ],
        )
    };
    let attributes = CFDictionary::from_slices(&keys, &values);
    // SAFETY: the dictionary holds the types each key asks for, and a null result
    // pointer is allowed.
    unsafe { SecItemAdd(attributes.as_opaque(), std::ptr::null_mut()) }
}
