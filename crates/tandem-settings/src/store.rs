//! The settings file on disk.
//!
//! The file is small and changes only when the human edits a setting, so writes are
//! synchronous. Each write goes through [`tandem_durable::write`]: a crash or power
//! loss leaves the old file or the new one, and the one before is kept as
//! `settings.json.bak`. A file that cannot be used is moved aside and the backup is
//! read instead, so a damaged file costs at most the last change.

use std::path::{Path, PathBuf};

use serde_json::Value;
use tandem_durable::Outcome;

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
    /// How reading the file went.
    outcome: Outcome,
}

impl SettingsStore {
    /// Loads `<profile>/settings.json`. A missing file gives the defaults. A file that
    /// cannot be read or parsed is moved aside to `settings.json.bad`, and the backup
    /// from the write before is used. Only when both are bad are the defaults used.
    #[must_use]
    pub fn open(profile: &Path) -> Self {
        let path = profile.join(FILE_NAME);
        let read = tandem_durable::read(&path, parse);
        let outcome = read.outcome();
        if outcome != Outcome::Clean {
            tracing::warn!(outcome = outcome.name(), "settings file was damaged");
        }
        let (settings, newer) = read.value.unwrap_or_default();
        Self {
            path,
            settings,
            newer,
            outcome,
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

    /// How reading the file went: clean, from the backup, or fresh after damage.
    #[must_use]
    pub fn outcome(&self) -> Outcome {
        self.outcome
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
        let mut json = serde_json::to_vec_pretty(&self.settings)?;
        json.push(b'\n');
        tandem_durable::write(&self.path, &json).map_err(|source| SettingsError::Io {
            path: self.path.clone(),
            source,
        })
    }
}

/// Parses a settings file. Returns the settings, and the file's version if it is newer
/// than this build.
fn parse(bytes: &[u8]) -> Result<(Settings, Option<u32>), String> {
    let value = serde_json::from_slice::<Value>(bytes).map_err(|e| e.to_string())?;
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
    let mut settings =
        serde_json::from_value::<Settings>(migrate(value, version)).map_err(|e| e.to_string())?;
    settings.version = VERSION;
    Ok((settings, newer))
}

/// Brings a file from an older version up to [`VERSION`].
///
/// Version 1 is the first. A file without a version is treated as version 1. Add a step
/// here when a later version changes what an existing field means, with a fixture in
/// `tests/fixtures/` that `tests/upgrade.rs` loads.
fn migrate(value: Value, _from: u32) -> Value {
    value
}

#[cfg(test)]
mod tests {
    use std::fs;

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
                passwords: Some(4),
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
        assert_eq!(store.outcome(), Outcome::Fresh);
    }

    #[test]
    fn a_damaged_file_falls_back_to_the_settings_before() {
        let d = dir();
        let mut store = SettingsStore::open(d.path());
        assert!(
            store
                .update(|s| s.search.engine = SearchEngine::Kagi)
                .is_ok()
        );
        assert!(
            store
                .update(|s| s.search.engine = SearchEngine::Bing)
                .is_ok()
        );
        let path = d.path().join(FILE_NAME);
        let full = fs::read(&path).unwrap_or_default();
        assert!(fs::write(&path, &full[..full.len() / 3]).is_ok());

        let again = SettingsStore::open(d.path());
        assert_eq!(
            again.get().search.engine,
            SearchEngine::Kagi,
            "not the defaults"
        );
        assert_eq!(again.outcome(), Outcome::Backup);
        // Every later open in the same launch sees the same settings.
        assert_eq!(SettingsStore::open(d.path()).get(), again.get());
    }

    #[test]
    fn an_unreadable_file_is_never_overwritten_with_defaults() {
        use std::os::unix::fs::PermissionsExt as _;
        let d = dir();
        let mut store = SettingsStore::open(d.path());
        assert!(
            store
                .update(|s| s.search.engine = SearchEngine::Kagi)
                .is_ok()
        );
        let path = d.path().join(FILE_NAME);
        assert!(fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).is_ok());
        if fs::read(&path).is_ok() {
            return; // Root reads anything.
        }
        let mut again = SettingsStore::open(d.path());
        assert!(again.update(|s| s.search.suggestions = false).is_ok());
        let aside = d.path().join("settings.json.bad");
        assert!(fs::set_permissions(&aside, fs::Permissions::from_mode(0o600)).is_ok());
        let kept = fs::read_to_string(&aside).unwrap_or_default();
        assert!(kept.contains("kagi"), "the unread file survives: {kept}");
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
