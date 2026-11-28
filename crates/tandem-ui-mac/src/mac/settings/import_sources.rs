//! What the import section says and stores for each browser.
//!
//! Kept apart from the AppKit views in `import` so the words and the settings
//! fields for every browser sit in one place, with tests.

use tandem_import::Source;
use tandem_settings::{ImportRecord, ImportSettings};

use super::plural;
use crate::model::browser::ImportedCounts;

/// The record of an earlier import from `source`, if there was one.
pub(super) fn record(settings: &ImportSettings, source: Source) -> Option<ImportRecord> {
    match source {
        Source::Safari => settings.safari,
        Source::Chrome => settings.chrome,
        Source::Arc => settings.arc,
        Source::Brave => settings.brave,
        Source::Zen => settings.zen,
        Source::Firefox => settings.firefox,
    }
}

/// Records a finished import from `source`.
pub(super) fn set_record(settings: &mut ImportSettings, source: Source, record: ImportRecord) {
    let slot = match source {
        Source::Safari => &mut settings.safari,
        Source::Chrome => &mut settings.chrome,
        Source::Arc => &mut settings.arc,
        Source::Brave => &mut settings.brave,
        Source::Zen => &mut settings.zen,
        Source::Firefox => &mut settings.firefox,
    };
    *slot = Some(record);
}

/// What an import from `source` brings, shown before it runs.
pub(super) fn ready_line(source: Source) -> &'static str {
    match source {
        Source::Safari => "Bookmarks and history.",
        Source::Chrome | Source::Brave => "Bookmarks and history from every profile.",
        Source::Arc => "Spaces, pinned tabs, favorites and history.",
        Source::Zen | Source::Firefox => "Bookmarks and history from every profile.",
    }
}

/// What an import added to the sidebar, or `None` when it added nothing.
pub(super) fn added_line(counts: ImportedCounts) -> Option<String> {
    let mut parts = Vec::new();
    if counts.folders > 0 {
        parts.push(format!(
            "{} to Pinned",
            plural(counts.folders, "folder", "folders")
        ));
    }
    if counts.essentials > 0 {
        parts.push(format!(
            "{} to Essentials",
            plural(counts.essentials, "page", "pages")
        ));
    }
    if parts.is_empty() {
        return None;
    }
    Some(format!("Added {}.", parts.join(" and ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_browser_has_its_own_record() {
        let mut settings = ImportSettings::default();
        let base = ImportRecord {
            at_unix: 1,
            bookmarks: 2,
            history: 3,
        };
        for (i, source) in Source::ALL.into_iter().enumerate() {
            assert_eq!(record(&settings, source), None);
            set_record(
                &mut settings,
                source,
                ImportRecord {
                    at_unix: i as u64,
                    ..base
                },
            );
        }
        for (i, source) in Source::ALL.into_iter().enumerate() {
            assert_eq!(record(&settings, source).map(|r| r.at_unix), Some(i as u64));
        }
    }

    #[test]
    fn lines_are_calm() {
        for source in Source::ALL {
            let line = ready_line(source);
            assert!(line.ends_with('.') && !line.contains('!'));
        }
    }

    #[test]
    fn added_line_names_what_changed() {
        assert_eq!(added_line(ImportedCounts::default()), None);
        let counts = ImportedCounts {
            folders: 2,
            pinned: 9,
            essentials: 1,
        };
        assert_eq!(
            added_line(counts).as_deref(),
            Some("Added 2 folders to Pinned and 1 page to Essentials.")
        );
        let only = ImportedCounts {
            essentials: 4,
            ..ImportedCounts::default()
        };
        assert_eq!(
            added_line(only).as_deref(),
            Some("Added 4 pages to Essentials.")
        );
    }
}
