//! A tab's history entries, read from Chromium's navigation controller, so the
//! app can tell which entry a back or forward step goes to before it starts.

use super::*;

/// An entry in a tab's history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Its place, 0 for the oldest.
    pub index: usize,
    /// Its address.
    pub url: String,
}

/// A tab's history: every entry, oldest first, and which is on show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// The entries' addresses, oldest first.
    pub urls: Vec<String>,
    /// The entry on show.
    pub current: usize,
}

impl History {
    /// The entry `offset` steps from the one on show, if there is one.
    #[must_use]
    pub fn at(&self, offset: isize) -> Option<HistoryEntry> {
        let index = self.current.checked_add_signed(offset)?;
        let url = self.urls.get(index)?.clone();
        Some(HistoryEntry { index, url })
    }
}

wrap_navigation_entry_visitor! {
    struct EntryVisitor {
        seen: Arc<Mutex<History>>,
    }

    impl NavigationEntryVisitor {
        fn visit(
            &self,
            entry: Option<&mut NavigationEntry>,
            current: ::std::os::raw::c_int,
            index: ::std::os::raw::c_int,
            _total: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let url = entry
                .map(|e| CefString::from(&e.url()).to_string())
                .unwrap_or_default();
            let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
            if current != 0 {
                seen.current = usize::try_from(index).unwrap_or_default();
            }
            seen.urls.push(url);
            1
        }
    }
}

impl LiveBrowser {
    /// The tab's history as it stands. Chromium visits every entry before this
    /// returns. UI thread only.
    #[must_use]
    pub fn history(&self) -> Option<History> {
        let host = self.browser.host()?;
        let seen = Arc::new(Mutex::new(History::default()));
        let mut visitor = EntryVisitor::new(Arc::clone(&seen));
        host.navigation_entries(Some(&mut visitor), 0);
        let history = seen.lock().unwrap_or_else(PoisonError::into_inner).clone();
        (!history.urls.is_empty()).then_some(history)
    }
}

impl BrowserHandle {
    /// The tab's history, once the browser has arrived. UI thread only.
    #[must_use]
    pub fn history(&self) -> Option<History> {
        self.slot.live()?.history()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_find_their_entry_or_none() {
        let h = History {
            urls: vec!["a".into(), "b".into(), "c".into()],
            current: 1,
        };
        assert_eq!(h.at(-1).map(|e| (e.index, e.url)), Some((0, "a".into())));
        assert_eq!(h.at(1).map(|e| e.index), Some(2));
        assert_eq!(h.at(-2), None);
        assert_eq!(h.at(2), None);
    }
}
