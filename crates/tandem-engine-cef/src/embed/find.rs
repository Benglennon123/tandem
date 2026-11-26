//! Find in page for embedded browsers.
//!
//! [`EmbeddedBrowser::find`] starts or steps a search with CEF's
//! `BrowserHost::find`. [`FindReporter`] turns CEF's find results into
//! [`PageEvent::FindResult`], which the chrome shows as a match count.

use cef::*;

use super::{EmbeddedBrowser, PageEvent, PageEvents};

impl EmbeddedBrowser {
    /// Searches the page for `query`, case insensitive, and highlights the matches.
    ///
    /// With `find_next` false this starts a new search and selects the first match.
    /// With it true this moves to the next match, or the previous one when
    /// `forward` is false. Results arrive as [`PageEvent::FindResult`].
    pub fn find(&self, query: &str, forward: bool, find_next: bool) {
        if query.is_empty() {
            self.stop_finding();
            return;
        }
        if let Some(host) = self.browser.host() {
            host.find(
                Some(&CefString::from(query)),
                i32::from(forward),
                0,
                i32::from(find_next),
            );
        }
    }

    /// Ends the search and clears its highlights.
    pub fn stop_finding(&self) {
        if let Some(host) = self.browser.host() {
            host.stop_finding(1);
        }
    }
}

/// Builds the find handler for one embedded browser.
pub(super) fn handler(events: PageEvents) -> FindHandler {
    FindReporter::new(events)
}

/// A CEF count or ordinal as an unsigned number. CEF reports -1 for none.
fn count(value: i32) -> u32 {
    u32::try_from(value).unwrap_or(0)
}

wrap_find_handler! {
    struct FindReporter {
        events: PageEvents,
    }

    impl FindHandler {
        fn on_find_result(
            &self,
            _browser: Option<&mut Browser>,
            _identifier: i32,
            count: i32,
            _selection_rect: Option<&Rect>,
            active_match_ordinal: i32,
            _final_update: i32,
        ) {
            // Partial updates still carry a usable count, so report each one.
            (self.events)(PageEvent::FindResult {
                active: self::count(active_match_ordinal),
                total: self::count(count),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::count;

    #[test]
    fn negative_counts_read_as_zero() {
        assert_eq!(count(-1), 0);
        assert_eq!(count(0), 0);
        assert_eq!(count(12), 12);
    }
}
