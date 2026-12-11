//! Asks macOS for Chromium's key, the way Chromium will.

use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFRetained, CFString, CFType};
use objc2_security::{
    SecItemCopyMatching, errSecItemNotFound, errSecSuccess, kSecAttrAccount, kSecAttrService,
    kSecClass, kSecClassGenericPassword, kSecMatchLimit, kSecMatchLimitOne, kSecReturnData,
    kSecUseAuthenticationUI, kSecUseDataProtectionKeychain,
};
// The replacement needs LocalAuthentication loaded at every launch.
#[allow(deprecated)]
use objc2_security::kSecUseAuthenticationUIFail;

use super::gate::Lookup;
use super::{ACCOUNT, SERVICE};

/// Looks the key up once. May block on macOS's keychain service, so never call it on
/// the main thread while something waits to be drawn.
///
/// The query is the one Chromium makes with CEF patch 0013 (`MakeGenericPasswordQuery`
/// in `crypto/apple/keychain_v2.mm`): same service, account and keychain. Like it, this
/// names no access group, so macOS searches the groups the app is signed with.
///
/// It asks for the value. The data protection keychain encrypts an item's attributes and
/// its value under different keys, so finding the attributes does not prove the value
/// opens, and the value is what Chromium needs. It is dropped here, unread but for its
/// length: Chromium takes an empty one for a failure too.
///
/// An item there has no access list, so macOS has nothing to prompt about. The query
/// also says to fail rather than show anything.
pub(super) fn lookup() -> Lookup {
    let service = CFString::from_static_str(SERVICE);
    let account = CFString::from_static_str(ACCOUNT);
    let yes = CFBoolean::new(true);
    #[allow(deprecated)]
    // SAFETY: these are constants the Security framework exports.
    let (keys, values): ([&CFString; 7], [&CFType; 7]) = unsafe {
        (
            [
                kSecClass,
                kSecAttrService,
                kSecAttrAccount,
                kSecMatchLimit,
                kSecReturnData,
                kSecUseDataProtectionKeychain,
                kSecUseAuthenticationUI,
            ],
            [
                kSecClassGenericPassword,
                &service,
                &account,
                kSecMatchLimitOne,
                yes,
                yes,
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
            Some(data) if !data.is_empty() => Lookup::Found,
            _ => Lookup::Failed(status),
        },
        errSecItemNotFound => Lookup::Missing,
        _ => Lookup::Failed(status),
    }
}
