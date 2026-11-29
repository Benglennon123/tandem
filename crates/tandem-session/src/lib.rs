//! Per-profile site state that tandem keeps itself, outside the engine.
//!
//! Chromium keeps cookies and storage in the profile's request context, and agent tabs
//! share it with the human's. See ADR 0026. What is left for tandem to keep is
//! [`SitePermissions`]: which sites the human let use the camera, microphone, location
//! and the like, in `<profile>/permissions.json`.

pub mod permissions;

use std::path::PathBuf;

pub use permissions::{SitePermissions, origin_of};

/// Errors from the session crate.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// Reading or writing the profile failed.
    #[error("io error at {path}: {source}")]
    Io {
        /// The file or directory involved.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// A file is not valid JSON for this format.
    #[error("bad permissions file: {0}")]
    Json(serde_json::Error),
    /// A file has a format version this build does not know.
    #[error("unknown permissions file version {0}")]
    UnknownVersion(u32),
}
