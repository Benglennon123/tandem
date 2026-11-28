//! Whether macOS lets tandem use the human's passkeys, and asking for it. macOS only.
//!
//! The first ceremony asks on its own. The welcome asks ahead of time, so the
//! question does not land in the middle of a sign-in.

use block2::RcBlock;
use objc2_authentication_services::{
    ASAuthorizationWebBrowserPublicKeyCredentialManager,
    ASAuthorizationWebBrowserPublicKeyCredentialManagerAuthorizationState as AuthState,
};

use crate::system::entitled;

/// Where passkey access stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasskeyAccess {
    /// This build is not signed with the passkey entitlement, so it cannot ask.
    NotEntitled,
    /// macOS has not asked yet.
    NotAsked,
    /// tandem may use passkeys.
    Allowed,
    /// The human said no. Only System Settings can change it.
    Denied,
}

fn from_state(state: AuthState) -> PasskeyAccess {
    match state {
        AuthState::Authorized => PasskeyAccess::Allowed,
        AuthState::NotDetermined => PasskeyAccess::NotAsked,
        _ => PasskeyAccess::Denied,
    }
}

/// Where passkey access stands now.
#[must_use]
pub fn access() -> PasskeyAccess {
    if !entitled() {
        return PasskeyAccess::NotEntitled;
    }
    // SAFETY: plain object creation and a property read.
    let state = unsafe {
        ASAuthorizationWebBrowserPublicKeyCredentialManager::new()
            .authorizationStateForPlatformCredentials()
    };
    from_state(state)
}

/// Asks macOS to let tandem use passkeys, then calls `done` with the answer, on any
/// thread. Calls it at once when there is nothing to ask.
pub fn request_access(done: impl FnOnce(PasskeyAccess) + Send + 'static) {
    let now = access();
    if now != PasskeyAccess::NotAsked {
        done(now);
        return;
    }
    let done = std::sync::Mutex::new(Some(done));
    let block = RcBlock::new(move |state: AuthState| {
        let Some(done) = done.lock().ok().and_then(|mut d| d.take()) else {
            return;
        };
        let answer = from_state(state);
        tracing::info!(?answer, "passkey access answered");
        done(answer);
    });
    // SAFETY: plain object creation. The block lives as long as the system needs it.
    unsafe {
        ASAuthorizationWebBrowserPublicKeyCredentialManager::new()
            .requestAuthorizationForPublicKeyCredentials(&block);
    }
}
