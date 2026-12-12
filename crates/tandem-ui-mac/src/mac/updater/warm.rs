//! Warms a staged update, so the first launch after it installs starts at once.
//!
//! The first time any code in a new bundle runs, macOS holds the exec while
//! `syspolicyd` runs a Gatekeeper and XProtect scan of the whole bundle: 1.5 to 2.5 s
//! for tandem. The result is kept per file, so it survives a rename but not a copy.
//! Sparkle installs by moving and swapping the staged bundle on one volume, never by
//! copying it. So once an update is staged, tandem runs the staged bundle's plain
//! helper once with no arguments. With no sandbox policy the helper stops at its first
//! line, the scan happens now in the background, and the relaunch into the update
//! skips it. See the launch findings in `docs/performance.md`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use objc2_foundation::NSBundle;

/// How many folders down Sparkle's installation folder a staged app may sit.
const DEPTH: usize = 4;

/// Runs each staged app's helper once on a background thread. Call on the main thread
/// once Sparkle says an update is staged.
pub(super) fn warm_staged() {
    let Some(dir) = installation_dir() else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("update warm".into())
        .spawn(move || {
            let helpers = staged_helpers(&dir, DEPTH);
            if helpers.is_empty() {
                tracing::info!("no staged update to warm");
            }
            for helper in helpers {
                let began = Instant::now();
                let ran = Command::new(&helper)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let elapsed_ms = began.elapsed().as_millis();
                match ran {
                    Ok(_) => tracing::info!(elapsed_ms, "staged update warmed"),
                    Err(error) => tracing::warn!(%error, "could not warm the staged update"),
                }
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start warming the staged update");
    }
}

/// Where Sparkle stages updates for this app:
/// `~/Library/Caches/<bundle id>/org.sparkle-project.Sparkle/Installation`.
fn installation_dir() -> Option<PathBuf> {
    let id = NSBundle::mainBundle().bundleIdentifier()?.to_string();
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library/Caches")
            .join(id)
            .join("org.sparkle-project.Sparkle/Installation"),
    )
}

/// The plain helper of each app found under `dir`, up to `depth` folders down.
/// Symbolic links are not followed.
fn staged_helpers(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    walk(dir, depth, &mut found);
    found
}

fn walk(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "app") {
            found.extend(plain_helper(&path));
        } else if depth > 0 {
            walk(&path, depth - 1, found);
        }
    }
}

/// `Contents/Frameworks/<name> Helper.app/Contents/MacOS/<name> Helper`, if the app
/// has one.
fn plain_helper(app: &Path) -> Option<PathBuf> {
    std::fs::read_dir(app.join("Contents/Frameworks"))
        .ok()?
        .flatten()
        .find_map(|entry| {
            let name = entry.file_name();
            let stem = name.to_str()?.strip_suffix(" Helper.app")?;
            let exe = entry
                .path()
                .join("Contents/MacOS")
                .join(format!("{stem} Helper"));
            exe.is_file().then_some(exe)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(root: &Path, at: &str) -> PathBuf {
        let app = root.join(at);
        let frameworks = app.join("Contents/Frameworks");
        for helper in ["tandem-shell Helper", "tandem-shell Helper (Renderer)"] {
            let macos = frameworks.join(format!("{helper}.app/Contents/MacOS"));
            std::fs::create_dir_all(&macos).unwrap();
            std::fs::write(macos.join(helper), b"").unwrap();
        }
        frameworks.join("tandem-shell Helper.app/Contents/MacOS/tandem-shell Helper")
    }

    #[test]
    fn finds_the_plain_helper_of_a_staged_app() {
        let dir = tempfile::tempdir().unwrap();
        let helper = app(dir.path(), "com.example/abc123/tandem.app");
        assert_eq!(staged_helpers(dir.path(), DEPTH), vec![helper]);
    }

    #[test]
    fn stays_within_its_depth() {
        let dir = tempfile::tempdir().unwrap();
        app(dir.path(), "a/b/c/d/e/tandem.app");
        assert!(staged_helpers(dir.path(), DEPTH).is_empty());
    }

    #[test]
    fn skips_an_app_without_helpers_and_a_missing_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("x/Other.app/Contents")).unwrap();
        assert!(staged_helpers(dir.path(), DEPTH).is_empty());
        assert!(staged_helpers(&dir.path().join("none"), DEPTH).is_empty());
    }
}
