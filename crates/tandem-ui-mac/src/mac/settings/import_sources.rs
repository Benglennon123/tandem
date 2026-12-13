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
pub(super) fn ready_line(source: Source, passwords: bool) -> &'static str {
    match (source, passwords) {
        (Source::Arc, false) => "Spaces, pinned tabs, favorites and history.",
        (Source::Arc, true) => "Spaces, pinned tabs, favorites, history and passwords.",
        (Source::Zen, false) => "Spaces, pinned tabs, Essentials, bookmarks and history.",
        (Source::Zen, true) => "Spaces, pinned tabs, Essentials, bookmarks, history and passwords.",
        (_, false) => "Bookmarks and history.",
        (_, true) => "Bookmarks, history and passwords.",
    }
}

/// What an import added to the sidebar, or `None` when it added nothing.
pub(super) fn added_line(counts: ImportedCounts) -> Option<String> {
    let mut parts = Vec::new();
    if counts.spaces > 0 {
        parts.push(plural(counts.spaces, "space", "spaces"));
    }
    if counts.essentials > 0 {
        parts.push(plural(counts.essentials, "Essential", "Essentials"));
    }
    if counts.pinned > 0 {
        parts.push(plural(counts.pinned, "pinned tab", "pinned tabs"));
    }
    let last = parts.pop()?;
    Some(if parts.is_empty() {
        format!("Added {last}.")
    } else {
        format!("Added {} and {last}.", parts.join(", "))
    })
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
            passwords: None,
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
            for passwords in [false, true] {
                let line = ready_line(source, passwords);
                assert!(line.ends_with('.') && !line.contains('!'));
                assert_eq!(line.contains("passwords"), passwords);
            }
        }
    }

    #[test]
    fn added_line_names_what_changed() {
        assert_eq!(added_line(ImportedCounts::default()), None);
        let counts = ImportedCounts {
            folders: 2,
            pinned: 9,
            ..ImportedCounts::default()
        };
        assert_eq!(added_line(counts).as_deref(), Some("Added 9 pinned tabs."));
        let arc = ImportedCounts {
            spaces: 3,
            essentials: 1,
            folders: 2,
            pinned: 9,
        };
        assert_eq!(
            added_line(arc).as_deref(),
            Some("Added 3 spaces, 1 Essential and 9 pinned tabs.")
        );
    }
}
