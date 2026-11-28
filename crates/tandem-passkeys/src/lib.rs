//! WebAuthn passkeys through the macOS system password manager.
//!
//! This crate owns everything between a page's `navigator.credentials` call and
//! Apple's AuthenticationServices browser API. See ADR 0011.
//!
//! - [`ceremony`] turns the page's WebAuthn options and the frame's URLs into a checked
//!   [`Ceremony`]. The origin always comes from the browser, never from the page.
//! - [`response`] turns what the system returns into the JSON the page receives.
//! - `access` (macOS only) reads and asks for permission to use passkeys, ahead of a
//!   ceremony.
//! - `system` (macOS only) runs a ceremony in `ASAuthorizationController`, so the system
//!   draws the passkey sheet and keys stay in iCloud Keychain.
//!
//! Nothing here stores, lists or returns a password or a private key. The system sheet
//! needs the human's presence, so agents cannot complete a ceremony on their own.

#![cfg_attr(target_os = "macos", allow(unsafe_code))]

#[cfg(target_os = "macos")]
pub mod access;
mod cbor;
pub mod ceremony;
pub mod response;
#[cfg(target_os = "macos")]
pub mod system;

pub use ceremony::{Assertion, Ceremony, ClientData, Kind, Registration, UserVerification};
pub use response::{AssertionResult, Attachment, RegistrationResult};

/// Why a ceremony failed. Each variant maps to the `DOMException` the page sees.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PasskeysError {
    /// The human cancelled, the request timed out, or tandem refused it.
    #[error("{0}")]
    NotAllowed(String),
    /// The origin may not use this RP ID, or the page is not a secure context.
    #[error("{0}")]
    Security(String),
    /// The request asks for something the system manager cannot do.
    #[error("{0}")]
    NotSupported(String),
    /// A credential in `excludeCredentials` already exists on this device.
    #[error("{0}")]
    InvalidState(String),
    /// The page's options are malformed.
    #[error("{0}")]
    Type(String),
    /// The page aborted the request.
    #[error("{0}")]
    Abort(String),
}

impl PasskeysError {
    /// The `DOMException` name the page sees, or `TypeError` for [`Self::Type`].
    #[must_use]
    pub fn dom_name(&self) -> &'static str {
        match self {
            Self::NotAllowed(_) => "NotAllowedError",
            Self::Security(_) => "SecurityError",
            Self::NotSupported(_) => "NotSupportedError",
            Self::InvalidState(_) => "InvalidStateError",
            Self::Type(_) => "TypeError",
            Self::Abort(_) => "AbortError",
        }
    }

    /// The error as `{"name": ..., "message": ...}` for the page script.
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::json!({ "name": self.dom_name(), "message": self.to_string() }).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_carry_dom_names() {
        let err = PasskeysError::InvalidState("already registered".into());
        let json: serde_json::Value = serde_json::from_str(&err.to_json()).unwrap();
        assert_eq!(json["name"], "InvalidStateError");
        assert_eq!(json["message"], "already registered");
    }
}
