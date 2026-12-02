//! Built-in ad and tracker blocking, with Brave's `adblock` engine.
//!
//! This crate owns the lists, the compiled engine and the plain rules:
//! - EasyList and EasyPrivacy, checked in under `lists/`. `build.rs` compiles them into
//!   a serialized engine that the app embeds, so launch only reads it back.
//! - [`Blocker`]: whether a request is blocked, and which selectors a page hides.
//! - [`blocking_on`] and [`override_for`]: how the global switch and a site's override
//!   decide whether blocking is on for a page.
//! - [`load_in_background`] and [`shared`]: the one engine for the whole process.
//!
//! It has no CEF and does no I/O. The engine asks it through the app. See ADR 0048.

mod blocker;
mod policy;
mod shared;
mod style;

pub use blocker::Blocker;
pub use policy::{blocking_on, override_for};
pub use shared::{load_in_background, shared};

/// Errors from ad blocking.
#[derive(Debug, thiserror::Error)]
pub enum AdblockError {
    /// The compiled lists could not be read back.
    #[error("the compiled lists did not load: {0}")]
    Load(String),
}
