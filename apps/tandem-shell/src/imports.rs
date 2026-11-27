//! Imports from other browsers: merging them into history at launch, and adding
//! their folders and favorites to the window in use.
//!
//! Imports made before history took them, or whose merge failed, catch up here.
//! A merged import is skipped, so this costs one small query per browser.

use std::path::PathBuf;

/// Merges stored imports into history on a thread of its own, with its own
/// connection, so the first window never waits on it.
pub(crate) fn merge_in_background(profile: PathBuf) {
    let spawned = std::thread::Builder::new()
        .name("tandem-import-merge".into())
        .spawn(move || {
            let merged = tandem_history::HistoryStore::open(&profile)
                .map_err(tandem_import::ImportError::from)
                .and_then(|store| tandem_import::merge_saved(&profile, &store));
            match merged {
                Ok(0) => {}
                Ok(n) => tracing::info!(imports = n, "earlier imports merged into history"),
                Err(error) => tracing::warn!(%error, "imports not merged into history"),
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start the import merge");
    }
}

/// Adds an import's Pinned folders and Essentials to the normal window used last.
pub(crate) fn apply_import(
    setup: &tandem_ui_mac::model::import_setup::ImportSetup,
) -> tandem_ui_mac::model::browser::ImportedCounts {
    crate::chrome::windows()
        .and_then(|w| w.most_recent_normal())
        .map(|chrome| chrome.apply_import(setup))
        .unwrap_or_default()
}
