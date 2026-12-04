//! Chrome extensions from the Chrome Web Store, for tandem's Alloy style tabs.
//!
//! Chromium's extension service runs in every tab already, but CEF has no way in
//! for an embedder. So tandem goes through the door Chromium keeps for installs by
//! other programs: a `<id>.json` file in `<cef cache>/External Extensions/` that
//! names a CRX on disk. Chromium installs it at the next launch, under its store
//! ID, and checks its signature. Chrome on the Mac leaves such an extension off
//! until a person approves it, through a dialog tandem cannot show, so a small
//! helper extension of tandem's turns on the ones tandem installed. See ADR 0047.
//!
//! - [`id`]: extension IDs and the Web Store pages that name them. Pure.
//! - [`update`]: the Web Store's update check, its URL and its answer. Pure.
//! - [`crx`]: checks that bytes are a CRX3 file. Pure.
//! - [`installed`]: the extensions tandem installed, kept in the profile.
//! - [`launch`]: the files Chromium and the helper read at launch.
//! - [`fetch`]: asks the Web Store and downloads CRX files.
//!
//! Everything is behind `TANDEM_EXTENSIONS=1` while it is being built. See [`enabled`].

pub mod crx;
pub mod fetch;
pub mod id;
pub mod installed;
pub mod launch;
pub mod update;

use std::path::PathBuf;
use std::sync::OnceLock;

pub use fetch::{Added, WebStore, add, update_all};
pub use id::ExtensionId;
pub use installed::{Installed, InstalledExtension};
pub use launch::prepare;

/// The environment variable that turns extensions on while they are being built.
pub const ENV: &str = tandem_core::flags::EXTENSIONS.name;

/// True when `TANDEM_EXTENSIONS` is on. Read once per process.
#[must_use]
pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| tandem_core::flags::EXTENSIONS.is_on())
}

/// Errors from installing, updating and loading extensions.
#[derive(Debug, thiserror::Error)]
pub enum ExtensionsError {
    /// Reading or writing a file failed.
    #[error("io error at {path}: {source}")]
    Io {
        /// The file or directory involved.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// A file is not valid JSON for its format.
    #[error("bad extensions file: {0}")]
    Json(#[from] serde_json::Error),
    /// The installed list has a format version this build does not know.
    #[error("unknown extensions file version {0}")]
    UnknownVersion(u32),
    /// The HTTP request failed.
    #[error("web store request failed: {0}")]
    Http(#[from] reqwest::Error),
    /// The Web Store answered, but not with an extension to install.
    #[error("web store: {0}")]
    Store(String),
    /// The download is not a CRX3 file.
    #[error("not a crx3 file: {0}")]
    BadCrx(&'static str),
}

/// Wraps an I/O error with the path it concerns.
pub(crate) fn io_error(path: &std::path::Path) -> impl FnOnce(std::io::Error) -> ExtensionsError {
    let path = path.to_path_buf();
    move |source| ExtensionsError::Io { path, source }
}
