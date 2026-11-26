//! Merges imports from other browsers into history at launch.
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
