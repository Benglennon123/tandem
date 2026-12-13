//! How much disk tandem's folders take, sent once a day as `disk_daily`.
//!
//! Three folders hold a profile: tandem's own, CEF's root, and the cache folder
//! Chromium keeps beside the root. Each file is counted in one part only, so the
//! parts add up to the total. Sizes only, never a path. See `disk_daily` in
//! docs/telemetry.md.

use std::fs;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use tandem_telemetry::{Disk, Event};

/// Folders under CEF's root that Chromium downloads by itself.
const COMPONENTS: [&str; 7] = [
    "component_crx_cache",
    "SODA",
    "SODALanguagePacks",
    "OptGuidePredictionModels",
    "OnDeviceHeadSuggestModel",
    "WasmTtsEngine",
    "WidevineCdm",
];

/// Measures the folders on a thread of its own and records the result. Call
/// once a day. The walk can take a second on a big cache, so it never runs on
/// the main thread.
pub(super) fn send() {
    let Ok(root) = crate::cache_dir() else {
        return;
    };
    let profile = tandem_core::paths::default_profile_dir();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let spawned = std::thread::Builder::new()
        .name("tandem-disk".to_owned())
        .spawn(move || {
            let disk = measure(&profile, &root, home.as_deref());
            tracing::info!(total_mb = disk.total, "disk measured");
            tandem_telemetry::record(Event::DiskDaily(disk));
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not measure disk use");
    }
}

/// Which part of [`Disk`] a folder counts toward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    HttpCache,
    CodeCache,
    Spaces,
    Components,
    Other,
}

/// The part for an entry of a Chromium folder, from its name and, inside
/// `Default`, its child's name.
fn part(top: &str, child: Option<&str>) -> Part {
    match (top, child) {
        ("Default", Some("Cache")) => Part::HttpCache,
        ("Default", Some("Code Cache")) => Part::CodeCache,
        _ if top.starts_with("space-") => Part::Spaces,
        _ if COMPONENTS.contains(&top) => Part::Components,
        _ => Part::Other,
    }
}

/// Where Chromium keeps the caches of a profile at `root`. On macOS a profile
/// under `~/Library/Application Support` keeps them at the same place under
/// `~/Library/Caches`. Anywhere else they stay in the profile.
fn cache_mirror(root: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let home = home?;
    let rest = root
        .strip_prefix(home.join("Library/Application Support"))
        .ok()?;
    Some(home.join("Library/Caches").join(rest))
}

/// Sizes tandem's profile, CEF's root and its cache folder.
fn measure(profile: &Path, root: &Path, home: Option<&Path>) -> Disk {
    let mut bytes = [0_u64; 6];
    let at = |p: Part| match p {
        Part::HttpCache => 1,
        Part::CodeCache => 2,
        Part::Spaces => 3,
        Part::Components => 4,
        Part::Other => 5,
    };
    bytes[0] = size(profile);
    let mirror = cache_mirror(root, home).filter(|m| m != root);
    for folder in std::iter::once(root).chain(mirror.as_deref()) {
        for (name, path) in entries(folder) {
            if name == "Default" {
                for (child, path) in entries(&path) {
                    bytes[at(part(&name, Some(&child)))] += size(&path);
                }
            } else {
                bytes[at(part(&name, None))] += size(&path);
            }
        }
    }
    let mb = |b: u64| u32::try_from(b / (1024 * 1024)).unwrap_or(u32::MAX);
    let parts = bytes.map(mb);
    Disk {
        total: parts.iter().fold(0_u32, |a, b| a.saturating_add(*b)),
        profile: parts[0],
        http_cache: parts[1],
        code_cache: parts[2],
        spaces: parts[3],
        components: parts[4],
        other: parts[5],
    }
}

/// A folder's entries by name. Empty when it cannot be read.
fn entries(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(read) = fs::read_dir(dir) else {
        return Vec::new();
    };
    read.flatten()
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect()
}

/// Bytes a file or folder takes on disk, counted in blocks so a sparse file
/// counts what it holds. Links are not followed. What cannot be read counts 0.
fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    let own = meta.blocks() * 512;
    if !meta.is_dir() {
        return own;
    }
    own + entries(path).iter().map(|(_, p)| size(p)).sum::<u64>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_mirror_application_support_only() {
        let home = Path::new("/Users/a");
        assert_eq!(
            cache_mirror(
                Path::new("/Users/a/Library/Application Support/tandem/cef"),
                Some(home)
            ),
            Some(PathBuf::from("/Users/a/Library/Caches/tandem/cef"))
        );
        assert_eq!(cache_mirror(Path::new("/tmp/x/cef"), Some(home)), None);
        assert_eq!(cache_mirror(Path::new("/tmp/x/cef"), None), None);
    }

    #[test]
    fn each_folder_counts_toward_one_part() {
        assert_eq!(part("Default", Some("Cache")), Part::HttpCache);
        assert_eq!(part("Default", Some("Code Cache")), Part::CodeCache);
        assert_eq!(part("Default", Some("Cookies")), Part::Other);
        assert_eq!(part("space-1234", None), Part::Spaces);
        assert_eq!(part("SODALanguagePacks", None), Part::Components);
        assert_eq!(part("GPUCache", None), Part::Other);
    }

    #[test]
    fn the_parts_add_up_to_the_total() -> std::io::Result<()> {
        let base = std::env::temp_dir().join(format!("tandem-disk-test-{}", std::process::id()));
        let home = base.join("home");
        let root = home.join("Library/Application Support/tandem/cef");
        let mirror = home.join("Library/Caches/tandem/cef");
        let profile = base.join("profile");
        let mb = vec![1_u8; 1024 * 1024];
        for (dir, file) in [
            (profile.clone(), "history.sqlite"),
            (mirror.join("Default/Cache"), "data"),
            (root.join("space-1"), "Cookies"),
            (root.join("SODA"), "model"),
            (root.join("Default"), "Cookies"),
        ] {
            fs::create_dir_all(&dir)?;
            fs::write(dir.join(file), &mb)?;
        }
        let disk = measure(&profile, &root, Some(&home));
        fs::remove_dir_all(&base)?;
        assert_eq!(
            (disk.profile, disk.http_cache, disk.spaces, disk.components),
            (1, 1, 1, 1)
        );
        assert_eq!(disk.code_cache, 0);
        assert!(disk.other >= 1);
        assert!(disk.total >= 5);
        Ok(())
    }
}
