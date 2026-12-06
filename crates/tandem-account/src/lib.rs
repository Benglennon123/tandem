//! The free, optional tandem account, signed in through WorkOS AuthKit.
//!
//! tandem is a public client: no secret ships in the app. Sign-in uses PKCE in the
//! system's web sign-in sheet, and only the refresh token is kept, in the Keychain.
//! Browsing never needs an account. See ADR 0063.
//!
//! - [`config`] holds the WorkOS client ID this build was made with and the redirect URI.
//! - [`pkce`] makes the verifier, challenge and state for one sign-in.
//! - [`authorize`] builds the AuthKit sign-in URL and reads the redirect back.
//! - [`claims`] reads an access token's claims for its expiry and session.
//! - [`workos`] exchanges a code and refreshes a session over HTTP.
//! - [`secrets`] keeps the refresh token, in the Keychain on macOS.
//! - [`account`] ties them together: sign in, a fresh access token, sign out.
//! - `sheet` (macOS only) opens the sign-in page in the system web sign-in sheet.

#![cfg_attr(target_os = "macos", allow(unsafe_code))]

pub mod account;
pub mod authorize;
pub mod claims;
pub mod config;
pub mod pkce;
pub mod secrets;
#[cfg(target_os = "macos")]
pub mod sheet;
pub mod workos;

pub use account::{Account, SignIn};
pub use config::Config;
pub use workos::{Authenticated, User};

/// Whether `TANDEM_ACCOUNT` turns the account on: `1`. Off by default until it ships.
#[must_use]
pub fn enabled() -> bool {
    tandem_core::flags::ACCOUNT.is_on()
}

/// Everything that can go wrong with the tandem account.
#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    /// This build has no WorkOS client ID, so it cannot sign in.
    #[error("this build has no account client ID")]
    NotConfigured,
    /// The redirect did not carry the state this sign-in sent.
    #[error("the sign-in reply did not match this sign-in")]
    StateMismatch,
    /// The redirect was not a sign-in reply.
    #[error("not a sign-in reply: {0}")]
    BadCallback(String),
    /// WorkOS said no, with its error code and message.
    #[error("sign-in refused: {code}: {message}")]
    Refused {
        /// The error code, such as `invalid_grant`.
        code: String,
        /// The human-readable reason.
        message: String,
    },
    /// The human closed the sign-in sheet.
    #[error("sign-in cancelled")]
    Cancelled,
    /// No session is kept, so there is nothing to refresh.
    #[error("not signed in")]
    SignedOut,
    /// An access token could not be read.
    #[error("bad access token: {0}")]
    BadToken(String),
    /// The network request failed.
    #[error("network: {0}")]
    Network(String),
    /// The Keychain could not be read or written.
    #[error("keychain: {0}")]
    Keychain(String),
    /// The system had no randomness to give.
    #[error("no randomness: {0}")]
    Random(String),
}

/// Results in this crate.
pub type Result<T> = std::result::Result<T, AccountError>;
