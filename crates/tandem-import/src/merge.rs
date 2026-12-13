//! Moves stored imports into tandem's history, so the command bar can find them.

use std::path::Path;

use tandem_history::{HistoryStore, Import, ImportedBookmark, ImportedPage, from_unix_secs};

use crate::{ImportError, ImportFile, Source, load};

/// Folder names are joined with this when a bookmark goes into history.
const FOLDER_SEPARATOR: &str = " / ";

impl ImportFile {
    /// This import in the shape history takes.
    #[must_use]
    pub fn to_history(&self) -> Import {
        Import {
            source: self.source.key().to_owned(),
            imported_at: from_unix_secs(i64::try_from(self.imported_at_unix).unwrap_or(0)),
            pages: self
                .data
                .history
                .iter()
                .map(|h| ImportedPage {
                    url: h.url.clone(),
                    title: h.title.clone(),
                    visits: h.visit_count,
                    last_visit: from_unix_secs(h.last_visit_unix),
                })
                .collect(),
            bookmarks: self
                .data
                .bookmarks
                .iter()
                .map(|b| ImportedBookmark {
                    url: b.url.clone(),
                    title: b.title.clone(),
                    folder: b.folder.join(FOLDER_SEPARATOR),
                })
                .collect(),
        }
    }
}

/// Merges every stored import in `profile` into `history`. An import merged before
/// is skipped, so this is cheap to run on every launch. Returns how many were new.
///
/// # Errors
///
/// [`ImportError::Store`] if history could not be written.
pub fn merge_saved(profile: &Path, history: &HistoryStore) -> Result<usize, ImportError> {
    let mut merged = 0;
    for source in Source::ALL {
        if let Some(file) = load(profile, source)
            && history.merge_import(&file.to_history())?
        {
            merged += 1;
        }
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Bookmark, HistoryEntry, Imported, VERSION};

    fn file() -> ImportFile {
        ImportFile {
            version: VERSION,
            source: Source::Chrome,
            imported_at_unix: 1_000,
            data: Imported {
                bookmarks: vec![Bookmark {
                    title: "Docs.rs".into(),
                    url: "https://docs.rs/".into(),
                    folder: vec!["Bookmarks Bar".into(), "Rust".into()],
                }],
                history: vec![HistoryEntry {
                    url: "https://a.test/".into(),
                    title: "A".into(),
                    visit_count: 4,
                    last_visit_unix: 900,
                }],
                ..Imported::default()
            },
        }
    }

    #[test]
    fn converts_folders_and_times() {
        let import = file().to_history();
        assert_eq!(import.source, "chrome");
        assert_eq!(import.imported_at, from_unix_secs(1_000));
        assert_eq!(import.pages[0].visits, 4);
        assert_eq!(import.pages[0].last_visit, from_unix_secs(900));
        assert_eq!(import.bookmarks[0].folder, "Bookmarks Bar / Rust");
    }

    #[test]
    fn saved_imports_merge_once() -> Result<(), Box<dyn std::error::Error>> {
        let profile = tempfile::tempdir()?;
        let dir = profile.path().join("import");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("chrome.json"), serde_json::to_vec(&file())?)?;
        let history = HistoryStore::in_memory()?;
        assert_eq!(merge_saved(profile.path(), &history)?, 1);
        assert_eq!(merge_saved(profile.path(), &history)?, 0);
        assert_eq!(
            history.get("https://a.test/")?.map(|e| e.human_visits),
            Some(4)
        );
        assert_eq!(history.bookmarks("rust", 5)?.len(), 1);
        Ok(())
    }
}
