//! Widevine, Google's DRM, stays out of tandem for now.
//!
//! The Widevine CDM's license allows its use only under an agreement with Google,
//! which tandem does not have. See Widevine in `docs/licenses.md`. Chromium's
//! component updater downloads the CDM into `WidevineCdm/` in CEF's profile
//! directory and loads it from there. [`apply`] puts a link at that path that
//! points nowhere. Chromium then cannot make the folder, so it never registers the
//! component: it neither downloads the CDM nor loads one. A copy an earlier build
//! downloaded is removed first.
//!
//! Turning off the whole component updater would do the same, but would also stop
//! the certificate revocation and Certificate Transparency lists it keeps fresh.
//!
//! `TANDEM_WIDEVINE=1` takes the link away and leaves Chromium's download on, for
//! `just media-test --suite drm`.
#![cfg_attr(not(feature = "cef"), allow(dead_code))]

use std::io;
use std::path::Path;

/// The folder Chromium keeps the CDM in, inside CEF's profile directory.
const DIR: &str = "WidevineCdm";

/// Where the link points. A path under a file, so nothing can ever be made there.
const NOWHERE: &str = "/dev/null/tandem-widevine-off";

/// Keeps the CDM out of the profile in `root`, or lets Chromium fetch it when
/// `TANDEM_WIDEVINE=1`. Must run before CEF initializes.
///
/// # Errors
///
/// Fails if the folder or link cannot be changed.
pub(crate) fn apply(root: &Path) -> io::Result<()> {
    if tandem_core::flags::WIDEVINE.is_on() {
        allow(root)
    } else {
        keep_out(root)
    }
}

/// Replaces whatever is at `root/WidevineCdm` with the link to nowhere.
fn keep_out(root: &Path) -> io::Result<()> {
    let path = root.join(DIR);
    match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            if std::fs::read_link(&path)? == Path::new(NOWHERE) {
                return Ok(());
            }
            std::fs::remove_file(&path)?;
        }
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(&path)?,
        Ok(_) => std::fs::remove_file(&path)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    std::fs::create_dir_all(root)?;
    link(&path)
}

/// Removes the link to nowhere, if it is there, so Chromium can fetch the CDM.
fn allow(root: &Path) -> io::Result<()> {
    let path = root.join(DIR);
    match std::fs::read_link(&path) {
        Ok(target) if target == Path::new(NOWHERE) => std::fs::remove_file(&path),
        _ => Ok(()),
    }
}

#[cfg(unix)]
fn link(path: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(NOWHERE, path)
}

#[cfg(not(unix))]
fn link(_path: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn points_nowhere(root: &Path) -> bool {
        std::fs::read_link(root.join(DIR)).is_ok_and(|t| t == Path::new(NOWHERE))
    }

    #[test]
    fn a_new_profile_gets_the_link() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("cef");
        keep_out(&root).unwrap();
        assert!(points_nowhere(&root));
        // Chromium checks the folder exists, then tries to make it. Both fail.
        assert!(!root.join(DIR).exists());
        assert!(std::fs::create_dir_all(root.join(DIR).join("4.10.0.0")).is_err());
    }

    #[test]
    fn a_downloaded_cdm_is_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let cdm = tmp.path().join(DIR).join("4.10.3112.0");
        std::fs::create_dir_all(&cdm).unwrap();
        std::fs::write(cdm.join("libwidevinecdm.dylib"), b"cdm").unwrap();
        keep_out(tmp.path()).unwrap();
        assert!(points_nowhere(tmp.path()));
    }

    #[test]
    fn running_twice_keeps_the_link() {
        let tmp = tempfile::tempdir().unwrap();
        keep_out(tmp.path()).unwrap();
        keep_out(tmp.path()).unwrap();
        assert!(points_nowhere(tmp.path()));
    }

    #[test]
    fn other_links_and_files_are_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(tmp.path(), tmp.path().join(DIR)).unwrap();
        keep_out(tmp.path()).unwrap();
        assert!(points_nowhere(tmp.path()));

        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(DIR), b"").unwrap();
        keep_out(tmp.path()).unwrap();
        assert!(points_nowhere(tmp.path()));
    }

    #[test]
    fn allowing_removes_only_the_link() {
        let tmp = tempfile::tempdir().unwrap();
        keep_out(tmp.path()).unwrap();
        allow(tmp.path()).unwrap();
        assert!(std::fs::symlink_metadata(tmp.path().join(DIR)).is_err());

        std::fs::create_dir(tmp.path().join(DIR)).unwrap();
        allow(tmp.path()).unwrap();
        assert!(tmp.path().join(DIR).is_dir());
    }
}
