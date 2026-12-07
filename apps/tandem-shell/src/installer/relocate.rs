//! Moves tandem from its disk image to Applications, and opens the copy.
//!
//! The bundle is copied with `ditto`, which keeps its signature, links and extended
//! attributes, first under a hidden name next to the destination, then renamed into
//! place, so a failed copy never leaves half an app in Applications. `/Applications`
//! comes first; a human who cannot write there gets `~/Applications`.
//!
//! The quarantine attribute is removed from the copy. The human already opened this
//! app through Gatekeeper, and a quarantined copy would be translocated again.
//!
//! An older tandem already in the destination goes to the Trash, never deleted. An
//! app of that name with another bundle id is left alone and the move stops.
#![cfg_attr(not(all(feature = "cef", target_os = "macos")), allow(dead_code))]

use std::path::{Path, PathBuf};
use std::process::Command;

use super::bundle_id;

/// Copies `bundle` to the first Applications folder that takes it, and returns the
/// copy's path.
pub(super) fn move_to_applications(bundle: &Path) -> anyhow::Result<PathBuf> {
    let name = bundle
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("{} has no name", bundle.display()))?;
    let id = bundle_id(bundle).ok_or_else(|| anyhow::anyhow!("no bundle id"))?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut last = anyhow::anyhow!("no Applications folder");
    for dir in destinations(home.as_deref()) {
        match copy_into(bundle, &dir, Path::new(name), &id, home.as_deref()) {
            Ok(copy) => return Ok(copy),
            Err(error) => {
                tracing::info!(dir = %dir.display(), %error, "could not move tandem here");
                last = error;
            }
        }
    }
    Err(last)
}

/// Opens `app` once this process has exited, so the copy is the only tandem running.
pub(super) fn open_after_exit(app: &Path) -> anyhow::Result<()> {
    Command::new("/bin/sh")
        .arg("-c")
        .arg(r#"while /bin/kill -0 "$1" 2>/dev/null; do /bin/sleep 0.2; done; /usr/bin/open "$2""#)
        .arg("sh")
        .arg(std::process::id().to_string())
        .arg(app)
        .spawn()?;
    Ok(())
}

/// Where tandem may go, in order: the system Applications folder, then the human's.
fn destinations(home: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    dirs.extend(home.map(|h| h.join("Applications")));
    dirs
}

fn copy_into(
    bundle: &Path,
    dir: &Path,
    name: &Path,
    id: &str,
    home: Option<&Path>,
) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let dest = dir.join(name);
    if dest.exists() {
        let theirs = bundle_id(&dest);
        anyhow::ensure!(
            replaceable(theirs.as_deref(), id),
            "{} is another app",
            dest.display()
        );
    }
    let staging = dir.join(format!(".{}.moving", name.display()));
    if staging.exists() {
        std::fs::remove_dir_all(&staging)?;
    }
    run(Command::new("/usr/bin/ditto").arg(bundle).arg(&staging))?;
    let staged = (|| {
        // The quarantine may not be there. Only a failed run of xattr itself matters.
        Command::new("/usr/bin/xattr")
            .args(["-d", "-r", "com.apple.quarantine"])
            .arg(&staging)
            .output()?;
        if dest.exists() {
            let trash = home
                .map(|h| h.join(".Trash"))
                .ok_or_else(|| anyhow::anyhow!("no Trash"))?;
            let to = free_name(&trash, name, |p| p.exists());
            std::fs::rename(&dest, &to)?;
            tracing::info!(from = %dest.display(), to = %to.display(), "older tandem moved to the Trash");
        }
        std::fs::rename(&staging, &dest)?;
        anyhow::Ok(())
    })();
    if let Err(error) = staged {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(error);
    }
    Ok(dest)
}

/// Whether an app already at the destination may go to the Trash: only another
/// copy of tandem may.
fn replaceable(theirs: Option<&str>, ours: &str) -> bool {
    theirs == Some(ours)
}

/// The first name in `dir` for `name` that is free, as Finder names a second copy in
/// the Trash: `tandem.app`, then `tandem 2.app`, `tandem 3.app` and on.
fn free_name(dir: &Path, name: &Path, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let ext = name
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} {n}{ext}")))
        .find(|p| !taken(p))
        .unwrap_or(first)
}

fn run(command: &mut Command) -> anyhow::Result<()> {
    let output = command.output()?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_applications_come_first_then_the_humans() {
        assert_eq!(
            destinations(Some(Path::new("/Users/h"))),
            vec![
                PathBuf::from("/Applications"),
                PathBuf::from("/Users/h/Applications")
            ]
        );
        assert_eq!(destinations(None), vec![PathBuf::from("/Applications")]);
    }

    #[test]
    fn only_another_tandem_is_replaced() {
        assert!(replaceable(
            Some("com.example.tandem"),
            "com.example.tandem"
        ));
        assert!(!replaceable(
            Some("com.example.other"),
            "com.example.tandem"
        ));
        assert!(!replaceable(None, "com.example.tandem"));
    }

    #[test]
    fn names_a_second_copy_in_the_trash_as_finder_does() {
        let trash = Path::new("/Users/h/.Trash");
        let name = Path::new("tandem.app");
        assert_eq!(free_name(trash, name, |_| false), trash.join("tandem.app"));
        let taken = [trash.join("tandem.app"), trash.join("tandem 2.app")];
        assert_eq!(
            free_name(trash, name, |p| taken.iter().any(|t| t == p)),
            trash.join("tandem 3.app")
        );
    }

    // ditto and xattr exist only on macOS.
    #[cfg(target_os = "macos")]
    #[test]
    fn copies_into_place_and_trashes_an_older_copy() {
        let root = std::env::temp_dir().join(format!("tandem-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let write_app = |at: &Path, marker: &str| {
            let contents = at.join("Contents");
            std::fs::create_dir_all(&contents).unwrap();
            let mut info = plist::Dictionary::new();
            info.insert("CFBundleIdentifier".into(), "com.example.tandem".into());
            plist::Value::Dictionary(info)
                .to_file_xml(contents.join("Info.plist"))
                .unwrap();
            std::fs::write(contents.join("marker"), marker).unwrap();
        };
        let image = root.join("image/tandem.app");
        let apps = root.join("Applications");
        let home = root.join("home");
        std::fs::create_dir_all(home.join(".Trash")).unwrap();
        write_app(&image, "new");
        write_app(&apps.join("tandem.app"), "old");

        let name = Path::new("tandem.app");
        let copy = copy_into(&image, &apps, name, "com.example.tandem", Some(&home)).unwrap();

        assert_eq!(copy, apps.join("tandem.app"));
        let marker = |app: &Path| std::fs::read_to_string(app.join("Contents/marker")).unwrap();
        assert_eq!(marker(&copy), "new");
        assert_eq!(marker(&home.join(".Trash/tandem.app")), "old");
        assert!(!apps.join(".tandem.app.moving").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn leaves_another_app_of_the_same_name_alone() {
        let root = std::env::temp_dir().join(format!("tandem-other-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let other = root.join("Applications/tandem.app/Contents");
        std::fs::create_dir_all(&other).unwrap();
        let image = root.join("image/tandem.app/Contents");
        std::fs::create_dir_all(&image).unwrap();

        let apps = root.join("Applications");
        let name = Path::new("tandem.app");
        let moved = copy_into(
            &root.join("image/tandem.app"),
            &apps,
            name,
            "com.example.tandem",
            None,
        );

        assert!(moved.is_err());
        assert!(other.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
