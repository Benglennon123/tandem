//! Asks the human to pick a browser's folder before an import reads it.
//!
//! Recent macOS blocks one app from reading another app's data, and can show a
//! "Data Access Blocked" notice when it tries. Picking the folder in an open panel
//! grants access to everything inside it, without Full Disk Access. The panel opens
//! on the browser's folder and says why it asks, so the human only selects Allow.

use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSOpenPanel};
use objc2_foundation::{NSString, NSURL};
use tandem_import::Source;

/// The panel's button.
const PROMPT: &str = "Allow";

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

/// What an import reads from the browser's folder, named in the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reads {
    /// Bookmarks and history.
    BookmarksAndHistory,
    /// Bookmarks, history and saved passwords.
    Everything,
    /// Saved passwords. See ADR 0073.
    Passwords,
}

impl Reads {
    fn words(self) -> &'static str {
        match self {
            Self::BookmarksAndHistory => "bookmarks and history",
            Self::Everything => "bookmarks, history and saved passwords",
            Self::Passwords => "saved passwords",
        }
    }
}

/// The panel's title.
pub(super) fn title(source: Source) -> String {
    format!("Import from {}", source.name())
}

/// The lines shown in the open panel: why macOS asks, and what to do.
pub(super) fn message(source: Source, reads: Reads) -> String {
    format!(
        "macOS asks before one app reads another app's files. \
         Select {PROMPT} to let tandem read your {name} {what} from \
         this folder. tandem only reads it and never changes it.",
        name = source.name(),
        what = reads.words()
    )
}

/// The folder the panel opens on: the browser's folder, or the nearest folder above
/// it that exists.
pub(super) fn start_dir(source: Source, home: &Path) -> PathBuf {
    let folder = source.folder_dir(home);
    folder
        .ancestors()
        .find(|p| p.is_dir())
        .map_or(folder.clone(), Path::to_path_buf)
}

/// Shows an open panel on `source`'s folder and waits for the human.
pub(super) fn ask(mtm: MainThreadMarker, source: Source, home: &Path, reads: Reads) -> Access {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setCanCreateDirectories(false);
    panel.setTitle(Some(&NSString::from_str(&title(source))));
    panel.setPrompt(Some(&NSString::from_str(PROMPT)));
    panel.setMessage(Some(&NSString::from_str(&message(source, reads))));
    if let Some(path) = start_dir(source, home).to_str() {
        let url = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(path), true);
        panel.setDirectoryURL(Some(&url));
    }
    tracing::info!(browser = source.key(), "asking for the browser's folder");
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
    fn panel_copy_names_the_browser_and_stays_calm() {
        for source in Source::ALL {
            let line = message(source, Reads::BookmarksAndHistory);
            assert!(line.starts_with("macOS asks"));
            assert!(line.contains(&format!("your {} bookmarks", source.name())));
            assert!(!line.contains('!'));
            let line = message(source, Reads::Passwords);
            assert!(line.contains(&format!("your {} saved passwords", source.name())));
            assert_eq!(title(source), format!("Import from {}", source.name()));
        }
    }

    #[test]
    fn the_panel_opens_on_the_nearest_folder_that_exists() {
        let home = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let support = home.path().join("Library/Application Support");
        assert!(std::fs::create_dir_all(&support).is_ok());
        assert_eq!(start_dir(Source::Arc, home.path()), support);
        let arc = support.join("Arc");
        assert!(std::fs::create_dir_all(arc.join("User Data")).is_ok());
        assert_eq!(start_dir(Source::Arc, home.path()), arc);
    }
}
