//! Tailors: CSS, and optional JavaScript, kept per site and applied on every visit.
//!
//! This crate owns the stored form ([`Tailor`]), its files in the profile
//! ([`TailorStore`]), review and approval, and the lint the review card shows
//! ([`lint`]). It is plain data: no async, no engine. Which pages a tailor matches,
//! and the set the engine applies, live in [`tandem_core::tailor`]. See
//! `docs/adr/0051-tailors-fit-a-site-to-you.md`.

pub mod lint;
pub mod store;
mod tailor;

pub use lint::{Flag, lint};
pub use store::TailorStore;
pub use tailor::{Body, MadeBy, Tailor, VERSION, Waiting};
pub use tandem_core::tailor::{ActiveTailor, RunAt, SitePattern, TailorSet};

/// The environment variable that turns tailors on, for the prototype.
pub const FLAG: &str = "TANDEM_TAILORS";

/// Whether `TANDEM_TAILORS` asks for tailors: `1`, `true` or `on`.
#[must_use]
pub fn enabled_by_env() -> bool {
    std::env::var(FLAG).is_ok_and(|v| matches!(v.trim(), "1" | "true" | "on"))
}

/// Errors from tailors.
#[derive(Debug, thiserror::Error)]
pub enum TailorsError {
    /// Reading or writing a tailor file failed.
    #[error("tailor file {path}: {source}")]
    Io {
        /// The file.
        path: String,
        /// What went wrong.
        source: std::io::Error,
    },
    /// A tailor file did not parse.
    #[error("tailor file {path} does not parse: {message}")]
    Parse {
        /// The file.
        path: String,
        /// What the parser said.
        message: String,
    },
    /// No tailor has this ID.
    #[error("no tailor `{0}`")]
    Unknown(String),
    /// The tailor broke a rule, such as having no site or no code.
    #[error("{0}")]
    Refused(String),
}
