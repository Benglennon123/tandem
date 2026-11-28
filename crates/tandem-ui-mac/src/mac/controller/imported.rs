//! Putting another browser's bookmarks into this window.
//!
//! The plan is `model::import_setup` and the model change is
//! `model::browser::imported`. This adds both to the window without showing any
//! of the new tabs, then redraws the sidebar.

use super::*;
use crate::model::browser::ImportedCounts;
use crate::model::import_setup::ImportSetup;

impl State {
    /// Adds an import's Pinned folders and Essentials to this window. Returns what
    /// was added.
    pub(crate) fn apply_import(&mut self, setup: &ImportSetup) -> ImportedCounts {
        let counts = self.browser.apply_import(setup);
        if !counts.is_empty() {
            self.render(ROWS_DURATION);
        }
        counts
    }
}
