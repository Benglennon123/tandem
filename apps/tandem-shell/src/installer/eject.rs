//! Ejects the disk image tandem was installed from, once the app runs from its copy.
//!
//! At launch, when this app does not run from a disk image itself, it looks for a
//! mounted image that holds an app with its own bundle id and ejects it.
//!
//! Only volumes `hdiutil` reports as disk images are candidates, so an external drive
//! that happens to hold a copy of tandem is never touched. The eject is a plain
//! `hdiutil detach`, never forced: if Finder still has a file open on the image, it
//! stays mounted and the next launch tries again. The image file itself is the human's
//! and stays where it was downloaded.

use std::path::{Path, PathBuf};

use super::{VOLUMES, bundle_id, runs_from_image, this_bundle};

/// Ejects the installer image on a thread of its own, so the first window never waits.
pub(crate) fn eject_in_background() {
    let spawned = std::thread::Builder::new()
        .name("tandem-installer-eject".into())
        .spawn(eject);
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start the installer eject");
    }
}

fn eject() {
    let Some(bundle) = this_bundle() else {
        return;
    };
    if runs_from_image(&bundle) {
        tracing::info!(bundle = %bundle.display(), "running from a disk image, left mounted");
        return;
    }
    let Some(id) = bundle_id(&bundle) else {
        return;
    };
    let info = match hdiutil_info() {
        Ok(info) => info,
        Err(error) => {
            tracing::warn!(%error, "could not list mounted disk images");
            return;
        }
    };
    for volume in mount_points(&info) {
        if !holds_app(&volume, &id) {
            continue;
        }
        match detach(&volume) {
            Ok(()) => tracing::info!(volume = %volume.display(), "installer image ejected"),
            Err(error) => {
                tracing::info!(volume = %volume.display(), %error, "installer image left mounted");
            }
        }
    }
}

/// What `hdiutil info -plist` says about every attached disk image.
fn hdiutil_info() -> anyhow::Result<plist::Value> {
    let output = std::process::Command::new("hdiutil")
        .args(["info", "-plist"])
        .output()?;
    anyhow::ensure!(output.status.success(), "hdiutil info failed");
    Ok(plist::Value::from_reader_xml(output.stdout.as_slice())?)
}

/// The mount points of every attached disk image under `/Volumes`.
fn mount_points(info: &plist::Value) -> Vec<PathBuf> {
    let images = info
        .as_dictionary()
        .and_then(|d| d.get("images"))
        .and_then(plist::Value::as_array);
    images
        .into_iter()
        .flatten()
        .filter_map(|image| image.as_dictionary()?.get("system-entities")?.as_array())
        .flatten()
        .filter_map(|entity| entity.as_dictionary()?.get("mount-point")?.as_string())
        .map(PathBuf::from)
        .filter(|p| p.starts_with(VOLUMES))
        .collect()
}

/// Whether a volume holds, at its top level, an app with this bundle id.
fn holds_app(volume: &Path, id: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(volume) else {
        return false;
    };
    entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .any(|app| bundle_id(&app).as_deref() == Some(id))
}

/// Ejects a mounted image. Not forced, so a busy image stays mounted.
fn detach(volume: &Path) -> anyhow::Result<()> {
    let output = std::process::Command::new("hdiutil")
        .arg("detach")
        .arg(volume)
        .arg("-quiet")
        .output()?;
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
    fn lists_only_disk_image_mount_points_under_volumes() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>framework</key><string>1</string>
  <key>images</key><array>
    <dict>
      <key>image-path</key><string>/Users/h/Downloads/tandem.dmg</string>
      <key>system-entities</key><array>
        <dict><key>dev-entry</key><string>/dev/disk4</string></dict>
        <dict>
          <key>dev-entry</key><string>/dev/disk4s1</string>
          <key>mount-point</key><string>/Volumes/tandem</string>
        </dict>
      </array>
    </dict>
    <dict>
      <key>image-path</key><string>/private/tmp/scratch.dmg</string>
      <key>system-entities</key><array>
        <dict>
          <key>dev-entry</key><string>/dev/disk5s1</string>
          <key>mount-point</key><string>/private/tmp/mnt</string>
        </dict>
      </array>
    </dict>
  </array>
</dict></plist>"#;
        let info = plist::Value::from_reader_xml(xml.as_bytes()).unwrap();
        assert_eq!(mount_points(&info), vec![PathBuf::from("/Volumes/tandem")]);
    }

    #[test]
    fn no_images_means_nothing_to_eject() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>images</key><array/></dict></plist>"#;
        let info = plist::Value::from_reader_xml(xml.as_bytes()).unwrap();
        assert!(mount_points(&info).is_empty());
    }

    #[test]
    fn matches_an_app_by_bundle_id() {
        let volume = std::env::temp_dir().join(format!("tandem-eject-{}", std::process::id()));
        let contents = volume.join("tandem.app/Contents");
        std::fs::create_dir_all(&contents).unwrap();
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleIdentifier".into(), "com.example.tandem".into());
        plist::Value::Dictionary(info)
            .to_file_xml(contents.join("Info.plist"))
            .unwrap();
        assert!(holds_app(&volume, "com.example.tandem"));
        assert!(!holds_app(&volume, "com.example.other"));
        std::fs::remove_dir_all(&volume).unwrap();
    }
}
