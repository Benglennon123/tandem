//! The extensions tandem installed, in `<profile>/extensions/`.
//!
//! `installed.json` lists each one's ID and version. Its CRX sits beside it in
//! `crx/<id>-<version>.crx`, where Chromium reads it at launch. Chromium keeps its
//! own unpacked copy, so the CRX only has to last until the launch after a change.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{ExtensionId, ExtensionsError, io_error};

/// Folder inside the profile.
const DIR: &str = "extensions";
/// The list's file name.
const FILE: &str = "installed.json";
/// Folder for CRX files, inside [`DIR`].
const CRX_DIR: &str = "crx";
/// Current on-disk format version.
const FORMAT_VERSION: u32 = 1;

/// One extension tandem installed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledExtension {
    /// Its store ID.
    pub id: ExtensionId,
    /// The version whose CRX is kept.
    pub version: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct File {
    version: u32,
    extensions: Vec<InstalledExtension>,
}

/// The installed list of one profile.
#[derive(Debug)]
pub struct Installed {
    dir: PathBuf,
    extensions: Vec<InstalledExtension>,
}

impl Installed {
    /// Reads the list in `profile`. A profile with none yet has an empty list.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or parsed, or has a newer format.
    pub fn open(profile: &Path) -> Result<Self, ExtensionsError> {
        let dir = profile.join(DIR);
        let path = dir.join(FILE);
        let extensions = match fs::read(&path) {
            Ok(bytes) => {
                let file: File = serde_json::from_slice(&bytes)?;
                if file.version != FORMAT_VERSION {
                    return Err(ExtensionsError::UnknownVersion(file.version));
                }
                file.extensions
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(io_error(&path)(e)),
        };
        Ok(Self { dir, extensions })
    }

    /// Every installed extension, in the order they were added.
    #[must_use]
    pub fn list(&self) -> &[InstalledExtension] {
        &self.extensions
    }

    /// The installed version of `id`, if it is installed.
    #[must_use]
    pub fn version_of(&self, id: &ExtensionId) -> Option<&str> {
        self.extensions
            .iter()
            .find(|e| &e.id == id)
            .map(|e| e.version.as_str())
    }

    /// Where the CRX of `id` at `version` is kept.
    #[must_use]
    pub fn crx_path(&self, id: &ExtensionId, version: &str) -> PathBuf {
        self.dir.join(CRX_DIR).join(format!("{id}-{version}.crx"))
    }

    /// The folder for tandem's helper extension, inside the extensions folder.
    #[must_use]
    pub fn helper_dir(&self) -> PathBuf {
        self.dir.join("helper")
    }

    /// Keeps `crx` as `id` at `version`, replacing any earlier version, and saves
    /// the list.
    ///
    /// # Errors
    ///
    /// When a file cannot be written.
    pub fn put(
        &mut self,
        id: ExtensionId,
        version: &str,
        crx: &[u8],
    ) -> Result<(), ExtensionsError> {
        if !is_version(version) {
            return Err(ExtensionsError::Store(format!("bad version {version:?}")));
        }
        let path = self.crx_path(&id, version);
        write_atomic(&path, crx)?;
        let old = self.version_of(&id).map(str::to_owned);
        self.extensions.retain(|e| e.id != id);
        self.extensions.push(InstalledExtension {
            id: id.clone(),
            version: version.to_owned(),
        });
        self.save()?;
        if let Some(old) = old.filter(|o| o != version) {
            remove_quietly(&self.crx_path(&id, &old));
        }
        Ok(())
    }

    /// Forgets `id` and deletes its CRX. Chromium removes the extension at the next
    /// launch. False if it was not installed.
    ///
    /// # Errors
    ///
    /// When the list cannot be written.
    pub fn remove(&mut self, id: &ExtensionId) -> Result<bool, ExtensionsError> {
        let Some(version) = self.version_of(id).map(str::to_owned) else {
            return Ok(false);
        };
        self.extensions.retain(|e| &e.id != id);
        self.save()?;
        remove_quietly(&self.crx_path(id, &version));
        Ok(true)
    }

    fn save(&self) -> Result<(), ExtensionsError> {
        let file = File {
            version: FORMAT_VERSION,
            extensions: self.extensions.clone(),
        };
        write_atomic(&self.dir.join(FILE), &serde_json::to_vec_pretty(&file)?)
    }
}

/// True for a Chrome extension version: one to four numbers joined by dots. Also
/// keeps the CRX file name inside its folder.
pub(crate) fn is_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    (1..=4).contains(&parts.len())
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 10 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// Writes `bytes` to a temp file beside `path`, then renames it into place, so a
/// crash never leaves half a file.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ExtensionsError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_error(parent))?;
    }
    let temp = path.with_extension("tmp");
    fs::write(&temp, bytes).map_err(io_error(&temp))?;
    fs::rename(&temp, path).map_err(io_error(path))
}

/// Deletes `path`, logging rather than failing when it cannot.
fn remove_quietly(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != ErrorKind::NotFound
    {
        tracing::warn!(path = %path.display(), %error, "could not delete an old extension file");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> ExtensionId {
        ExtensionId::parse(text).unwrap()
    }

    const VIMIUM: &str = "dbepggeogbaibhgnhhndojpepiihcmeb";
    const UBOL: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";

    #[test]
    fn a_new_profile_has_none() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Installed::open(dir.path()).unwrap().list().is_empty());
    }

    #[test]
    fn keeps_each_extension_and_its_crx() {
        let dir = tempfile::tempdir().unwrap();
        let mut installed = Installed::open(dir.path()).unwrap();
        installed.put(id(VIMIUM), "2.4.2", b"one").unwrap();
        installed.put(id(UBOL), "1.0", b"two").unwrap();

        let again = Installed::open(dir.path()).unwrap();
        assert_eq!(again.version_of(&id(VIMIUM)), Some("2.4.2"));
        assert_eq!(again.list().len(), 2);
        let crx = again.crx_path(&id(VIMIUM), "2.4.2");
        assert_eq!(fs::read(crx).unwrap(), b"one");
    }

    #[test]
    fn a_new_version_replaces_the_old_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut installed = Installed::open(dir.path()).unwrap();
        installed.put(id(VIMIUM), "2.4.1", b"old").unwrap();
        installed.put(id(VIMIUM), "2.4.2", b"new").unwrap();
        assert_eq!(installed.list().len(), 1);
        assert_eq!(installed.version_of(&id(VIMIUM)), Some("2.4.2"));
        assert!(!installed.crx_path(&id(VIMIUM), "2.4.1").exists());
        assert!(installed.crx_path(&id(VIMIUM), "2.4.2").exists());
    }

    #[test]
    fn removing_forgets_it_and_its_crx() {
        let dir = tempfile::tempdir().unwrap();
        let mut installed = Installed::open(dir.path()).unwrap();
        installed.put(id(VIMIUM), "2.4.2", b"one").unwrap();
        assert!(installed.remove(&id(VIMIUM)).unwrap());
        assert!(!installed.remove(&id(VIMIUM)).unwrap());
        assert!(Installed::open(dir.path()).unwrap().list().is_empty());
        assert!(!installed.crx_path(&id(VIMIUM), "2.4.2").exists());
    }

    #[test]
    fn only_real_versions_are_kept() {
        assert!(is_version("2.4.2"));
        assert!(is_version("2026.1127.1828"));
        assert!(!is_version("../x"));
        assert!(!is_version("1..2"));
        assert!(!is_version("1.2.3.4.5"));
        let dir = tempfile::tempdir().unwrap();
        let mut installed = Installed::open(dir.path()).unwrap();
        assert!(installed.put(id(VIMIUM), "../../evil", b"x").is_err());
        assert!(installed.list().is_empty());
    }

    #[test]
    fn newer_formats_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(DIR).join(FILE);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"version":9,"extensions":[]}"#).unwrap();
        assert!(matches!(
            Installed::open(dir.path()),
            Err(ExtensionsError::UnknownVersion(9))
        ));
    }
}
