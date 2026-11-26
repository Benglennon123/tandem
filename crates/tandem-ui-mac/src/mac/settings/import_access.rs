//! Asks the human to pick a browser's folder before an import reads it.
//!
//! Recent macOS blocks one app from reading another app's data, and can show a
//! "Data Access Blocked" notice when it tries. Picking the folder in an open panel
//! grants access to everything inside it, without Full Disk Access. Firefox and Zen
//! import the same way.

use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{NSString, NSURL};
use tandem_import::Source;

/// How the folder question ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Access {
    /// The human picked the browser's folder, or one that holds it.
    Granted,
    /// The human closed the panel.
    Cancelled,
    /// The human picked some other folder.
    WrongFolder,
}

/// The line shown in the open panel.
pub(super) fn message(source: Source) -> String {
    format!(
        "Choose the {} folder, then select Open. tandem reads only this folder.",
        source.name()
    )
}

/// Shows an open panel on `source`'s data folder and waits for the human.
pub(super) fn ask(mtm: MainThreadMarker, source: Source, home: &Path) -> Access {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setMessage(Some(&NSString::from_str(&message(source))));
    let dir = source.data_dir(home);
    if let Some(path) = dir.to_str() {
        let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(path), true);
        panel.setDirectoryURL(Some(&url));
    }
    if panel.runModal() != NSModalResponseOK {
        return Access::Cancelled;
    }
    let chosen: Option<PathBuf> = panel
        .URL()
        .and_then(|url| url.path())
        .map(|p| PathBuf::from(p.to_string()));
    match chosen {
        Some(chosen) if source.is_covered_by(home, &chosen) => Access::Granted,
        Some(chosen) => {
            tracing::info!(
                browser = source.key(),
                chosen = %chosen.display(),
                "picked folder does not hold the browser's data"
            );
            Access::WrongFolder
        }
        None => Access::Cancelled,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_message_names_the_browser() {
        let line = message(Source::Chrome);
        assert!(line.starts_with("Choose the Chrome folder"));
        assert!(!line.contains('!'));
    }
}
