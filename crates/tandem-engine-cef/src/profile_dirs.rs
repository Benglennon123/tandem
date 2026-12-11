//! Where named profiles live on disk, and how one is deleted.
//!
//! A folder must be a direct child of CEF's root cache path. For any other folder
//! CEF logs "Cannot create profile at path" and quietly keeps the profile in memory
//! instead. See ADR 0018.
#![cfg_attr(not(feature = "cef"), allow(dead_code))]

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use tandem_core::SessionId;

/// What a named profile's folder starts with. Its session follows.
const PREFIX: &str = "space-";

/// What the folder of a profile being deleted starts with.
const DELETED_PREFIX: &str = "deleted-space-";

/// Where release 0.1.0 meant to keep named profiles. CEF refused the folders in it,
/// so they are empty.
const OLD_PROFILES_DIR: &str = "profiles";

/// Where a named profile keeps its cookies, cache and storage.
#[must_use]
pub(crate) fn profile_dir(root: &Path, session: SessionId) -> PathBuf {
    root.join(format!("{PREFIX}{session}"))
}

/// True for the folder of a named profile. False for Default's, and for the empty path
/// of a private window.
#[must_use]
pub(crate) fn is_named(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(PREFIX))
}

/// Renames the folder of `session`, so no profile opens it again. False when it has
/// none, as for a space that never showed a page.
pub(crate) fn set_aside(root: &Path, session: SessionId) -> std::io::Result<bool> {
    let to = root.join(format!("{DELETED_PREFIX}{session}"));
    match std::fs::rename(profile_dir(root, session), to) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Removes every folder set aside, and the empty ones 0.1.0 left. Returns what could
/// not be removed. The next launch tries again.
pub(crate) fn remove_set_aside(root: &Path) -> Vec<std::io::Error> {
    let entries = |dir: &Path| std::fs::read_dir(dir).into_iter().flatten().flatten();
    let failed = entries(root)
        .filter(|e| e.file_name().to_string_lossy().starts_with(DELETED_PREFIX))
        .filter_map(|e| std::fs::remove_dir_all(e.path()).err())
        .collect();
    // `remove_dir` refuses a folder that holds anything, so no data can go here.
    let old = root.join(OLD_PROFILES_DIR);
    for entry in entries(&old) {
        let _ = std::fs::remove_dir(entry.path());
    }
    let _ = std::fs::remove_dir(old);
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_profile_has_its_own_folder_directly_under_the_root() {
        let root = Path::new("/tmp/cef");
        let a = SessionId::new();
        let b = SessionId::new();
        // CEF keeps a profile in memory when its folder sits any deeper.
        assert_eq!(profile_dir(root, a).parent(), Some(root));
        assert_ne!(profile_dir(root, a), profile_dir(root, b));
        assert_eq!(profile_dir(root, a), profile_dir(root, a));
    }

    #[test]
    fn named_profiles_are_told_from_default_and_private() {
        let root = Path::new("/tmp/cef");
        assert!(is_named(&profile_dir(root, SessionId::new())));
        for other in [root, &root.join("Default"), Path::new("")] {
            assert!(!is_named(other), "{}", other.display());
        }
    }

    #[test]
    fn deleting_takes_only_the_dropped_profiles() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let (gone, kept, never_opened) = (SessionId::new(), SessionId::new(), SessionId::new());
        for dir in [
            profile_dir(root, gone),
            profile_dir(root, kept),
            root.join("Default"),
        ] {
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("Cookies"), "made up").unwrap();
        }
        assert!(set_aside(root, gone).unwrap());
        assert!(!set_aside(root, never_opened).unwrap());
        assert!(!profile_dir(root, gone).exists());
        assert!(remove_set_aside(root).is_empty());
        let mut left: Vec<_> = std::fs::read_dir(root)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        left.sort();
        assert_eq!(left, [root.join("Default"), profile_dir(root, kept)]);
        assert!(profile_dir(root, kept).join("Cookies").exists());
    }

    #[test]
    fn the_old_folder_goes_only_when_empty() {
        let root = tempfile::tempdir().unwrap();
        let old = root.path().join(OLD_PROFILES_DIR);
        std::fs::create_dir_all(old.join("empty")).unwrap();
        std::fs::create_dir_all(old.join("full")).unwrap();
        std::fs::write(old.join("full/file"), "kept").unwrap();
        remove_set_aside(root.path());
        assert!(!old.join("empty").exists());
        assert!(old.join("full/file").exists());
        std::fs::remove_file(old.join("full/file")).unwrap();
        remove_set_aside(root.path());
        assert!(!old.exists());
    }
}
