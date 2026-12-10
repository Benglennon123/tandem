//! What Chromium and the helper read at launch.
//!
//! - `<cef cache>/External Extensions/<id>.json` names each installed extension's
//!   CRX and version. Chromium installs a new one, updates a changed one, and
//!   removes one whose file is gone. tandem owns that folder.
//! - `<profile>/extensions/helper/` is tandem's helper extension, with
//!   `allowed.json` listing the IDs it turns on. The app loads it unpacked.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::installed::write_atomic;
use crate::{ExtensionId, ExtensionsError, Installed, io_error};

/// Chromium's folder for extensions other programs install, in its profile root.
const EXTERNAL_DIR: &str = "External Extensions";

/// The helper's files, written into the profile at each launch.
const HELPER: &[(&str, &str)] = &[
    ("manifest.json", include_str!("../helper/manifest.json")),
    ("sw.js", include_str!("../helper/sw.js")),
];

/// One `External Extensions` file.
#[derive(Debug, Serialize)]
struct External<'a> {
    external_crx: &'a Path,
    external_version: &'a str,
}

/// Writes the launch files for the extensions installed in `profile`. Returns the
/// helper's folder, for the app to load unpacked, or `None` with no extension to turn
/// on: the helper's worker takes a renderer of its own in every space's profile.
///
/// # Errors
///
/// When the installed list cannot be read or a file cannot be written.
pub fn prepare(profile: &Path, cef_cache: &Path) -> Result<Option<PathBuf>, ExtensionsError> {
    let installed = Installed::open(profile)?;
    write_external(&installed, &cef_cache.join(EXTERNAL_DIR))?;
    let helper = installed.helper_dir();
    write_helper(&installed, &helper)?;
    tracing::info!(
        extensions = installed.list().len(),
        helper = %helper.display(),
        "extensions ready for launch"
    );
    Ok((!installed.list().is_empty()).then_some(helper))
}

/// One file per installed extension, and none for any other.
fn write_external(installed: &Installed, dir: &Path) -> Result<(), ExtensionsError> {
    fs::create_dir_all(dir).map_err(io_error(dir))?;
    for extension in installed.list() {
        let crx = installed.crx_path(&extension.id, &extension.version);
        let json = serde_json::to_vec(&External {
            external_crx: &crx,
            external_version: &extension.version,
        })?;
        write_if_changed(&dir.join(format!("{}.json", extension.id)), &json)?;
    }
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(io_error(dir)(e)),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let stale = path.extension().is_some_and(|e| e == "json")
            && path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(ExtensionId::parse)
                .is_some_and(|id| installed.version_of(&id).is_none());
        if stale {
            fs::remove_file(&path).map_err(io_error(&path))?;
            tracing::info!(path = %path.display(), "extension removed for next launch");
        }
    }
    Ok(())
}

/// The helper's files and its list of IDs to turn on.
fn write_helper(installed: &Installed, dir: &Path) -> Result<(), ExtensionsError> {
    for (name, text) in HELPER {
        write_if_changed(&dir.join(name), text.as_bytes())?;
    }
    let ids: Vec<&ExtensionId> = installed.list().iter().map(|e| &e.id).collect();
    write_if_changed(&dir.join("allowed.json"), &serde_json::to_vec(&ids)?)
}

/// Writes only when the bytes differ, so an unchanged launch touches nothing.
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<(), ExtensionsError> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(());
    }
    write_atomic(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIMIUM: &str = "dbepggeogbaibhgnhhndojpepiihcmeb";
    const UBOL: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";

    fn id(text: &str) -> ExtensionId {
        ExtensionId::parse(text).unwrap()
    }

    #[test]
    fn names_each_crx_for_chromium() {
        let profile = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut installed = Installed::open(profile.path()).unwrap();
        installed.put(id(VIMIUM), "2.4.2", b"crx").unwrap();

        prepare(profile.path(), cache.path()).unwrap();

        let file = cache
            .path()
            .join(EXTERNAL_DIR)
            .join(format!("{VIMIUM}.json"));
        let json: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(json["external_version"], "2.4.2");
        let crx = installed.crx_path(&id(VIMIUM), "2.4.2");
        assert_eq!(json["external_crx"], crx.to_str().unwrap());
    }

    #[test]
    fn drops_files_for_extensions_no_longer_installed() {
        let profile = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut installed = Installed::open(profile.path()).unwrap();
        installed.put(id(VIMIUM), "2.4.2", b"crx").unwrap();
        installed.put(id(UBOL), "1.0", b"crx").unwrap();
        prepare(profile.path(), cache.path()).unwrap();

        installed.remove(&id(UBOL)).unwrap();
        let external = cache.path().join(EXTERNAL_DIR);
        fs::write(external.join("notes.txt"), "keep").unwrap();
        prepare(profile.path(), cache.path()).unwrap();

        assert!(external.join(format!("{VIMIUM}.json")).exists());
        assert!(!external.join(format!("{UBOL}.json")).exists());
        assert!(external.join("notes.txt").exists());
    }

    #[test]
    fn no_helper_loads_without_extensions() {
        let profile = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        assert_eq!(prepare(profile.path(), cache.path()).unwrap(), None);
    }

    #[test]
    fn the_helper_turns_on_only_what_tandem_installed() {
        let profile = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let mut installed = Installed::open(profile.path()).unwrap();
        installed.put(id(VIMIUM), "2.4.2", b"crx").unwrap();

        let helper = prepare(profile.path(), cache.path()).unwrap().unwrap();

        let manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(helper.join("manifest.json")).unwrap()).unwrap();
        assert_eq!(manifest["permissions"], serde_json::json!(["management"]));
        assert!(helper.join("sw.js").exists());
        let allowed: Vec<String> =
            serde_json::from_slice(&fs::read(helper.join("allowed.json")).unwrap()).unwrap();
        assert_eq!(allowed, vec![VIMIUM.to_owned()]);
    }
}
