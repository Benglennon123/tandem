//! Remembers that a profile's data is under the real key.
//!
//! Without it a lost key looks the same as a profile from release 0.1.0, whose data is
//! under Chromium's mock key: both have cookies and no Keychain item. The file sits in
//! CEF's root folder, beside the data it speaks for, so it covers every profile in there
//! and moves with them to a new Mac.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The file's name in CEF's root folder.
const NAME: &str = "tandem-key.json";

/// What it holds. Only its being there is read.
const CONTENTS: &[u8] = b"{\"key\":\"keychain\"}\n";

fn path(root: &Path) -> PathBuf {
    root.join(NAME)
}

/// Whether the data under `root` was ever under the real key. A file that is there but
/// cannot be read counts: asking the human once too often costs less than a new key made
/// without a word.
pub(crate) fn used(root: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path(root)), Err(e) if e.kind() == ErrorKind::NotFound)
}

/// Remembers it. Does nothing when it already is.
pub(crate) fn set_used(root: &Path) -> std::io::Result<()> {
    // The launch and the quit may both get here.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    if used(root) {
        return Ok(());
    }
    tandem_durable::write(&path(root), CONTENTS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_profile_has_not_used_the_key() {
        let root = tempfile::tempdir().unwrap();
        assert!(!used(root.path()));
        assert!(!used(&root.path().join("not-made-yet")));
    }

    #[test]
    fn a_profile_from_the_mock_keychain_has_not_either() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("Default")).unwrap();
        std::fs::write(root.path().join("Default/Cookies"), b"v10").unwrap();
        assert!(!used(root.path()));
    }

    #[test]
    fn it_is_remembered_once_set() {
        let root = tempfile::tempdir().unwrap();
        set_used(root.path()).unwrap();
        assert!(used(root.path()));
        set_used(root.path()).unwrap();
        assert!(!tandem_durable::backup_path(&path(root.path())).exists());
    }

    #[test]
    fn a_damaged_marker_still_counts() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(path(root.path()), b"").unwrap();
        assert!(used(root.path()));
    }

    #[test]
    fn a_write_cut_short_does_not() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(tandem_durable::temp_path(&path(root.path())), CONTENTS).unwrap();
        assert!(!used(root.path()));
    }
}
