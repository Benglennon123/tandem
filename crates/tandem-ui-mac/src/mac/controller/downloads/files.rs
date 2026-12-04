//! What the Downloads list asks of Finder: open a file, show it, show the
//! Downloads folder, and the icon Finder gives a file.

use std::path::{Path, PathBuf};

use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSWorkspace};
use objc2_foundation::{NSArray, NSString, NSURL};

fn file_url(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

/// Opens a downloaded file with its default app. Gatekeeper checks quarantined
/// files first.
pub(super) fn open_file(path: &Path) {
    if !NSWorkspace::sharedWorkspace().openURL(&file_url(path)) {
        tracing::warn!(path = %path.display(), "could not open the download");
    }
}

/// Shows a downloaded file selected in a Finder window.
pub(super) fn show_in_finder(path: &Path) {
    let urls = NSArray::from_retained_slice(&[file_url(path)]);
    NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&urls);
}

/// Opens your Downloads folder in Finder, where your downloads go.
pub(super) fn open_downloads_folder() {
    let Some(home) = std::env::var_os("HOME") else {
        tracing::warn!("no home folder for the downloads folder");
        return;
    };
    open_file(&PathBuf::from(home).join("Downloads"));
}

/// The icon Finder shows for the file at `path`: its own once it is on disk,
/// a plain document before.
pub(super) fn file_icon(path: &Path) -> Retained<NSImage> {
    NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&path.to_string_lossy()))
}
