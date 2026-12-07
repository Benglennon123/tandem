//! Where tandem runs from, and tidying up after the disk image it ships in.
//!
//! tandem ships as a disk image. Two things go wrong with it on its own:
//!
//! - Opened straight from the image, tandem runs from a read-only volume, or from a
//!   hidden translocated copy, so it cannot update itself and vanishes when the image is
//!   ejected. `relocate` offers to move it to Applications and opens the copy.
//! - Copied to Applications, tandem leaves the image mounted, so a "tandem" drive stays
//!   in Finder. `eject` ejects it once the copy runs.
//!
//! See `docs/adr/0067-tidy-up-after-the-disk-image.md`.

use std::path::{Path, PathBuf};

#[cfg(all(feature = "cef", target_os = "macos"))]
mod ask;
mod eject;
mod relocate;

#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) use ask::offer_move;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) use eject::eject_in_background;

/// Where macOS mounts volumes, disk images included.
const VOLUMES: &str = "/Volumes";

/// This running app's `.app` bundle, if it runs from one.
fn this_bundle() -> Option<PathBuf> {
    std::env::current_exe().ok().and_then(|e| bundle_of(&e))
}

/// The `.app` bundle an executable sits in, such as `tandem.app` for
/// `tandem.app/Contents/MacOS/tandem-shell`.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

/// Whether a bundle runs from a disk image rather than from where it was copied to.
///
/// A quarantined app opened straight from an image runs from a randomised read-only
/// copy under `AppTranslocation`, so that counts as running from the image too.
fn runs_from_image(bundle: &Path) -> bool {
    bundle.starts_with(VOLUMES)
        || bundle
            .components()
            .any(|c| c.as_os_str() == "AppTranslocation")
}

/// A bundle's `CFBundleIdentifier`, read from its `Info.plist`.
fn bundle_id(bundle: &Path) -> Option<String> {
    let info = plist::Value::from_file(bundle.join("Contents/Info.plist")).ok()?;
    info.as_dictionary()?
        .get("CFBundleIdentifier")?
        .as_string()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_bundle_of_the_executable() {
        let exe = Path::new("/Applications/tandem.app/Contents/MacOS/tandem-shell");
        assert_eq!(
            bundle_of(exe),
            Some(PathBuf::from("/Applications/tandem.app"))
        );
        assert_eq!(bundle_of(Path::new("/usr/local/bin/tandem-shell")), None);
    }

    #[test]
    fn a_copy_does_not_run_from_an_image() {
        assert!(!runs_from_image(Path::new("/Applications/tandem.app")));
        assert!(!runs_from_image(Path::new(
            "/Users/h/Applications/tandem.app"
        )));
    }

    #[test]
    fn an_image_or_its_translocated_copy_does() {
        assert!(runs_from_image(Path::new("/Volumes/tandem/tandem.app")));
        let translocated = "/private/var/folders/ab/xyz/T/AppTranslocation/0A1B/d/tandem.app";
        assert!(runs_from_image(Path::new(translocated)));
    }

    #[test]
    fn reads_the_bundle_id() {
        let bundle = std::env::temp_dir().join(format!("tandem-id-{}.app", std::process::id()));
        let contents = bundle.join("Contents");
        std::fs::create_dir_all(&contents).unwrap();
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleIdentifier".into(), "com.example.tandem".into());
        plist::Value::Dictionary(info)
            .to_file_xml(contents.join("Info.plist"))
            .unwrap();
        assert_eq!(bundle_id(&bundle).as_deref(), Some("com.example.tandem"));
        std::fs::remove_dir_all(&bundle).unwrap();
        assert_eq!(bundle_id(&bundle), None);
    }
}
