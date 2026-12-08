//! The picture book's folder in the profile: one JPEG per picture, named by its
//! file number, and the index beside them.
//!
//! Pictures are written for a cache, through
//! [`tandem_durable::replace_cached`]: a crash never leaves a torn one, and a
//! picture lost to a power cut is taken again on the next visit. The index is
//! written through [`tandem_durable::write`]. Opening the store deletes any
//! picture the index does not name, so a crash between the two never leaks
//! disk. Every call does file work, so run them off the main thread.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::PictureBookError;
use crate::index::Index;

/// The folder's name in the profile.
pub const FOLDER: &str = "pictures";

/// The index's name in the folder.
const INDEX: &str = "index.json";

/// The pictures' extension.
const EXTENSION: &str = "jpg";

/// The picture book's folder.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    /// The store in `profile`, the profile's folder.
    #[must_use]
    pub fn in_profile(profile: &Path) -> Self {
        Self {
            dir: profile.join(FOLDER),
        }
    }

    /// The store in `dir` itself.
    #[must_use]
    pub fn at(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Reads the index, or starts an empty one, and deletes every file in the
    /// folder the index does not name.
    #[must_use]
    pub fn open(&self) -> Index {
        let read = tandem_durable::read(&self.dir.join(INDEX), Index::from_json);
        let index = read.value.unwrap_or_default();
        let named: HashSet<u64> = index.files().collect();
        let mut swept = 0_usize;
        if let Ok(entries) = fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let stray = picture_number(&path).is_some_and(|n| !named.contains(&n))
                    || is_stray_temp(&path);
                if stray && fs::remove_file(&path).is_ok() {
                    swept += 1;
                }
            }
        }
        tracing::debug!(
            pictures = index.len(),
            kb = index.bytes() >> 10,
            swept,
            "picture book opened"
        );
        index
    }

    /// Where picture `file` lives.
    #[must_use]
    pub fn path_of(&self, file: u64) -> PathBuf {
        self.dir.join(format!("{file}.{EXTENSION}"))
    }

    /// Writes picture `file`.
    ///
    /// # Errors
    /// The folder or the file could not be written.
    pub fn write(&self, file: u64, jpeg: &[u8]) -> Result<(), PictureBookError> {
        tandem_durable::replace_cached(&self.path_of(file), jpeg)?;
        Ok(())
    }

    /// Reads picture `file`.
    ///
    /// # Errors
    /// The file is missing or could not be read.
    pub fn read(&self, file: u64) -> Result<Vec<u8>, PictureBookError> {
        Ok(fs::read(self.path_of(file))?)
    }

    /// Deletes pictures `files`. One already gone is fine.
    pub fn remove(&self, files: &[u64]) {
        for &file in files {
            match fs::remove_file(self.path_of(file)) {
                Err(e) if e.kind() != ErrorKind::NotFound => {
                    tracing::warn!(error = %e, file, "could not delete a picture");
                }
                _ => {}
            }
        }
    }

    /// Writes `index`.
    ///
    /// # Errors
    /// The index could not be written.
    pub fn save(&self, index: &Index) -> Result<(), PictureBookError> {
        let json = index.to_json()?;
        tandem_durable::write(&self.dir.join(INDEX), &json)?;
        Ok(())
    }

    /// Deletes the whole folder: history was cleared.
    ///
    /// # Errors
    /// The folder is there and could not be deleted.
    pub fn clear(&self) -> Result<(), PictureBookError> {
        match fs::remove_dir_all(&self.dir) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    /// The bytes the folder's files take, pictures and index.
    #[must_use]
    pub fn disk_bytes(&self) -> u64 {
        fs::read_dir(&self.dir)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|e| e.metadata().ok())
                    .map(|m| m.len())
                    .sum()
            })
            .unwrap_or(0)
    }
}

/// The number of a picture file, from its name.
fn picture_number(path: &Path) -> Option<u64> {
    if path.extension()? != EXTENSION {
        return None;
    }
    path.file_stem()?.to_str()?.parse().ok()
}

/// A picture's temp file a crash left behind.
fn is_stray_temp(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(&format!(".{EXTENSION}.tmp")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::index::{Fit, key_of};

    const VIEW: Fit = Fit {
        width: 1280.0,
        height: 820.0,
        dark: false,
    };

    #[test]
    fn pictures_and_the_index_survive_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::in_profile(dir.path());
        let mut index = store.open();
        let key = key_of("", "https://a.com/").unwrap();
        let kept = index.keep(&key, 3, VIEW, None, 1);
        store.write(kept.file, b"jpg").unwrap();
        store.save(&index).unwrap();

        let again = store.open();
        assert_eq!(again, index);
        assert_eq!(store.read(kept.file).unwrap(), b"jpg");
    }

    #[test]
    fn opening_sweeps_pictures_the_index_does_not_name() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::in_profile(dir.path());
        let index = store.open();
        store.save(&index).unwrap();
        store.write(42, b"orphan").unwrap();
        fs::write(store.dir().join("43.jpg.tmp"), b"torn").unwrap();
        let _ = store.open();
        assert!(!store.path_of(42).exists());
        assert!(!store.dir().join("43.jpg.tmp").exists());
        assert!(store.dir().join("index.json").exists());
    }

    #[test]
    fn a_bad_index_starts_an_empty_book() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::in_profile(dir.path());
        fs::create_dir_all(store.dir()).unwrap();
        fs::write(store.dir().join("index.json"), b"{not json").unwrap();
        assert!(store.open().is_empty());
    }

    #[test]
    fn removing_and_clearing() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::in_profile(dir.path());
        store.write(1, b"a").unwrap();
        store.write(2, b"b").unwrap();
        store.remove(&[1, 99]);
        assert!(!store.path_of(1).exists());
        assert!(store.disk_bytes() > 0);
        store.clear().unwrap();
        assert!(!store.dir().exists());
        assert_eq!(store.disk_bytes(), 0);
    }
}
