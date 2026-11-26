//! The settings file on disk.
//!
//! The file is small and changes only when the human edits a setting, so writes are
//! synchronous. Each write goes to a temporary file first and is renamed into place, so
//! a crash never leaves half a file.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{Settings, SettingsError, VERSION};

/// The settings file's name inside the profile directory.
pub const FILE_NAME: &str = "settings.json";

/// The settings file and what it holds.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    settings: Settings,
    /// Set when the file came from a newer tandem. Its settings are used but the file
    /// is never overwritten.
    newer: Option<u32>,
}

impl SettingsStore {
    /// Loads `<profile>/settings.json`. A missing file gives the defaults. A file that
    /// does not parse is moved aside to `settings.json.bad` and the defaults are used.
    #[must_use]
    pub fn open(profile: &Path) -> Self {
        let path = profile.join(FILE_NAME);
        let (settings, newer) = match fs::read(&path) {
            Ok(bytes) => load(&path, &bytes),
            Err(e) if e.kind() == ErrorKind::NotFound => (Settings::default(), None),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "could not read settings");
                (Settings::default(), None)
            }
        };
        Self {
            path,
            settings,
            newer,
        }
    }

    /// The current settings.
    #[must_use]
    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// The file's path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Changes the settings and writes the file.
    ///
    /// # Errors
    ///
    /// [`SettingsError::NewerVersion`] if the file came from a newer build, or
    /// [`SettingsError::Io`] if the write failed. The change stays in memory either way.
    pub fn update(&mut self, f: impl FnOnce(&mut Settings)) -> Result<(), SettingsError> {
        f(&mut self.settings);
        self.settings.version = VERSION;
        if let Some(version) = self.newer {
            return Err(SettingsError::NewerVersion(version));
        }
        self.save()
    }

    fn save(&self) -> Result<(), SettingsError> {
        let io = |source| SettingsError::Io {
            path: self.path.clone(),
            source,
        };
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(io)?;
        }
        let mut json = serde_json::to_vec_pretty(&self.settings)?;
        json.push(b'\n');
        let tmp = self.path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(io)?;
        fs::rename(&tmp, &self.path).map_err(io)
    }
}

/// Parses a settings file. Returns the settings, and the file's version if it is newer
/// than this build.
fn load(path: &Path, bytes: &[u8]) -> (Settings, Option<u32>) {
    let value = match serde_json::from_slice::<Value>(bytes) {
        Ok(v) => v,
        Err(error) => {
            set_aside(path, &error);
            return (Settings::default(), None);
        }
    };
    let version = value
        .get("version")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0);
    let newer = (version > VERSION).then_some(version);
    if newer.is_some() {
        tracing::warn!(
            version,
            "settings file is from a newer tandem. Using it read only"
        );
    }
    match serde_json::from_value::<Settings>(migrate(value, version)) {
        Ok(mut settings) => {
            settings.version = VERSION;
            (settings, newer)
        }
        Err(error) => {
            set_aside(path, &error);
            (Settings::default(), None)
        }
    }
}

/// Brings a file from an older version up to [`VERSION`].
///
/// Version 1 is the first. A file without a version is treated as version 1. Add a step
/// here when a later version changes what an existing field means.
fn migrate(value: Value, _from: u32) -> Value {
    value
}

fn set_aside(path: &Path, error: &serde_json::Error) {
    let bad = path.with_extension("json.bad");
    tracing::warn!(path = %path.display(), %error, "settings file is damaged. Starting fresh");
    if let Err(error) = fs::rename(path, &bad) {
        tracing::warn!(%error, "could not move the damaged settings file aside");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ImportRecord, SearchEngine};

    fn dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap_or_else(|e| panic!("tempdir: {e}"))
    }

    #[test]
    fn missing_file_gives_defaults() {
        let d = dir();
        let store = SettingsStore::open(d.path());
        assert_eq!(store.get(), &Settings::default());
        assert!(!store.path().exists());
    }

    #[test]
    fn update_round_trips() {
        let d = dir();
        let mut store = SettingsStore::open(d.path());
        let result = store.update(|s| {
            s.search.engine = SearchEngine::Kagi;
            s.import.chrome = Some(ImportRecord {
                at_unix: 1,
                bookmarks: 2,
                history: 3,
            });
        });
        assert!(result.is_ok(), "{result:?}");
        let again = SettingsStore::open(d.path());
        assert_eq!(again.get(), store.get());
        assert_eq!(again.get().search.engine, SearchEngine::Kagi);
    }

    #[test]
    fn missing_sections_and_unknown_fields_are_fine() {
        let d = dir();
        let path = d.path().join(FILE_NAME);
        let written = fs::write(&path, r#"{"version":1,"zoom":{"default":1.25}}"#);
        assert!(written.is_ok());
        let store = SettingsStore::open(d.path());
        assert_eq!(store.get(), &Settings::default());
    }

    #[test]
    fn file_without_version_loads() {
        let d = dir();
        let path = d.path().join(FILE_NAME);
        let written = fs::write(&path, r#"{"search":{"engine":{"kind":"bing"}}}"#);
        assert!(written.is_ok());
        let store = SettingsStore::open(d.path());
        assert_eq!(store.get().search.engine, SearchEngine::Bing);
        assert_eq!(store.get().version, VERSION);
        // Older files have no suggestions field. Suggestions start on.
        assert!(store.get().search.suggestions);
    }

    #[test]
    fn damaged_file_is_set_aside() {
        let d = dir();
        let path = d.path().join(FILE_NAME);
        assert!(fs::write(&path, "{not json").is_ok());
        let store = SettingsStore::open(d.path());
        assert_eq!(store.get(), &Settings::default());
        assert!(!path.exists());
        assert!(d.path().join("settings.json.bad").exists());
    }

    #[test]
    fn newer_file_is_read_but_not_overwritten() {
        let d = dir();
        let path = d.path().join(FILE_NAME);
        let newer = r#"{"version":99,"search":{"engine":{"kind":"kagi"}}}"#;
        assert!(fs::write(&path, newer).is_ok());
        let mut store = SettingsStore::open(d.path());
        assert_eq!(store.get().search.engine, SearchEngine::Kagi);
        let result = store.update(|s| s.search.engine = SearchEngine::Bing);
        assert!(matches!(result, Err(SettingsError::NewerVersion(99))));
        assert_eq!(fs::read_to_string(&path).unwrap_or_default(), newer);
    }
}
