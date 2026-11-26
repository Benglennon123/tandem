//! The human's settings, kept in one small versioned file in the profile directory.
//!
//! This crate owns the settings model and its file, `<profile>/settings.json`. It holds
//! no UI. The macOS settings window in `tandem-ui-mac` reads and edits it through
//! [`SettingsStore`].
//!
//! # Adding a section
//!
//! Other features add their own section without touching the ones here:
//!
//! 1. Add a struct that derives `Default`, `Serialize` and `Deserialize`, with
//!    `#[serde(default)]` on the struct so missing fields take their defaults.
//! 2. Add it as a field of [`Settings`], also with a default.
//!
//! Older files load without the new section and get its defaults. Unknown fields are
//! ignored, so an older build still reads a newer file. Bump [`VERSION`] only when an
//! existing field changes meaning, and add a step to `store::migrate` for it.

mod search;
mod store;

use serde::{Deserialize, Serialize};

pub use search::{SearchEngine, validate_template};
pub use store::{FILE_NAME, SettingsStore};

/// Current file format version.
pub const VERSION: u32 = 1;

/// Everything the human can change, one field per section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// File format version. Always [`VERSION`] once loaded.
    pub version: u32,
    /// Where the command bar sends searches.
    pub search: SearchSettings,
    /// What was imported from other browsers, and when.
    pub import: ImportSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            search: SearchSettings::default(),
            import: ImportSettings::default(),
        }
    }
}

/// The search section.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    /// The engine the command bar uses for text that is not a URL.
    pub engine: SearchEngine,
    /// Show the engine's live suggestions in the command bar as you type.
    pub suggestions: bool,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            engine: SearchEngine::default(),
            suggestions: true,
        }
    }
}

/// The import section. Each browser is imported once.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportSettings {
    /// Set once Safari was imported.
    pub safari: Option<ImportRecord>,
    /// Set once Chrome was imported.
    pub chrome: Option<ImportRecord>,
}

/// One finished import.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImportRecord {
    /// When it finished, in seconds since the Unix epoch.
    pub at_unix: u64,
    /// Bookmarks brought in.
    pub bookmarks: usize,
    /// History entries brought in.
    pub history: usize,
}

/// Everything that can go wrong in `tandem-settings`.
#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    /// Reading or writing the settings file failed.
    #[error("settings file {path}: {source}")]
    Io {
        /// The file.
        path: std::path::PathBuf,
        /// The cause.
        source: std::io::Error,
    },
    /// The settings could not be encoded.
    #[error("encoding settings: {0}")]
    Encode(#[from] serde_json::Error),
    /// The file was written by a newer tandem. It is left alone.
    #[error("settings file is version {0}, newer than this build understands")]
    NewerVersion(u32),
    /// A custom search URL has no `%s`.
    #[error("the search URL needs %s where the search goes")]
    MissingPlaceholder,
    /// A custom search URL is not an http or https URL.
    #[error("the search URL must start with https:// or http://")]
    BadSearchUrl,
}
