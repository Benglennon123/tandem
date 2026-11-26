//! Find in page, as plain data.
//!
//! Each tab keeps its own query, whether its find bar is open, and the last match
//! count its page reported. The AppKit layer shows the active tab's entry and turns
//! the [`FindRequest`]s returned here into calls on the page.

use std::collections::HashMap;

use tandem_core::TabId;

/// One search to run on a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FindRequest {
    /// Text to find. Empty means stop finding and clear the highlights.
    pub query: String,
    /// Search towards the end of the page.
    pub forward: bool,
    /// Step from the current match rather than start a new search.
    pub find_next: bool,
}

/// What the page reported for the current query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FindCount {
    /// The 1-based match that is selected. 0 when none is.
    pub active: u32,
    /// How many matches the page has.
    pub total: u32,
}

/// One tab's find state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TabFind {
    /// The text being searched for. Kept after the bar closes, for the next ⌘F or ⌘G.
    pub query: String,
    /// The find bar shows over this tab.
    pub open: bool,
    /// The last count the page reported, if any since the query changed.
    pub count: Option<FindCount>,
}

impl TabFind {
    /// The match count as the bar shows it: "3 of 12", "No matches", or nothing.
    #[must_use]
    pub fn label(&self) -> String {
        match self.count {
            _ if self.query.is_empty() => String::new(),
            None => String::new(),
            Some(c) if c.total == 0 => "No matches".to_owned(),
            Some(c) => format!("{} of {}", c.active.max(1), c.total),
        }
    }
}

/// Find state for every tab.
#[derive(Debug, Clone, Default)]
pub struct Finds {
    tabs: HashMap<TabId, TabFind>,
}

impl Finds {
    /// A tab's find state, if it ever searched.
    #[must_use]
    pub fn get(&self, tab: TabId) -> Option<&TabFind> {
        self.tabs.get(&tab)
    }

    /// True when the tab's find bar is open.
    #[must_use]
    pub fn is_open(&self, tab: TabId) -> bool {
        self.tabs.get(&tab).is_some_and(|f| f.open)
    }

    /// Opens the tab's find bar. Returns a request to highlight the kept query
    /// again, if the bar was closed and has one.
    pub fn open(&mut self, tab: TabId) -> Option<FindRequest> {
        let find = self.tabs.entry(tab).or_default();
        if find.open {
            return None;
        }
        find.open = true;
        (!find.query.is_empty()).then(|| FindRequest {
            query: find.query.clone(),
            forward: true,
            find_next: false,
        })
    }

    /// Closes the tab's find bar. The query stays. Returns true if it was open.
    pub fn close(&mut self, tab: TabId) -> bool {
        match self.tabs.get_mut(&tab) {
            Some(find) if find.open => {
                find.open = false;
                find.count = None;
                true
            }
            _ => false,
        }
    }

    /// The human typed in the find bar. Returns the new search, or `None` if the
    /// query did not change.
    pub fn set_query(&mut self, tab: TabId, query: &str) -> Option<FindRequest> {
        let find = self.tabs.entry(tab).or_default();
        if find.query == query {
            return None;
        }
        query.clone_into(&mut find.query);
        find.count = None;
        Some(FindRequest {
            query: find.query.clone(),
            forward: true,
            find_next: false,
        })
    }

    /// Moves to the next or previous match, opening the bar if it was closed.
    /// Returns `None` when the tab has no query yet.
    pub fn step(&mut self, tab: TabId, forward: bool) -> Option<FindRequest> {
        let find = self.tabs.entry(tab).or_default();
        if find.query.is_empty() {
            find.open = true;
            return None;
        }
        // A closed bar cleared its highlights, so start the search over.
        let find_next = find.open;
        find.open = true;
        Some(FindRequest {
            query: find.query.clone(),
            forward,
            find_next,
        })
    }

    /// Records the count the page reported. Ignored while the bar is closed.
    /// Returns true if it changed.
    pub fn set_count(&mut self, tab: TabId, count: FindCount) -> bool {
        match self.tabs.get_mut(&tab) {
            Some(find) if find.open && !find.query.is_empty() && find.count != Some(count) => {
                find.count = Some(count);
                true
            }
            _ => false,
        }
    }

    /// Forgets tabs for which `keep` returns false, such as closed ones.
    pub fn retain(&mut self, mut keep: impl FnMut(TabId) -> bool) {
        self.tabs.retain(|tab, _| keep(*tab));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_starts_a_new_search() {
        let a = TabId::new();
        let mut finds = Finds::default();
        assert_eq!(finds.open(a), None);
        let req = finds.set_query(a, "rust");
        assert_eq!(
            req,
            Some(FindRequest {
                query: "rust".into(),
                forward: true,
                find_next: false
            })
        );
        assert_eq!(finds.set_query(a, "rust"), None);
    }

    #[test]
    fn steps_continue_while_open() {
        let a = TabId::new();
        let mut finds = Finds::default();
        finds.open(a);
        finds.set_query(a, "a");
        let next = finds.step(a, true).map(|r| (r.forward, r.find_next));
        assert_eq!(next, Some((true, true)));
        let prev = finds.step(a, false).map(|r| (r.forward, r.find_next));
        assert_eq!(prev, Some((false, true)));
    }

    #[test]
    fn step_after_close_reopens_and_starts_over() {
        let a = TabId::new();
        let mut finds = Finds::default();
        finds.open(a);
        finds.set_query(a, "a");
        assert!(finds.close(a));
        assert!(!finds.close(a));
        let req = finds.step(a, true);
        assert!(finds.is_open(a));
        assert_eq!(req.map(|r| r.find_next), Some(false));
    }

    #[test]
    fn step_without_query_opens_the_bar() {
        let a = TabId::new();
        let mut finds = Finds::default();
        assert_eq!(finds.step(a, true), None);
        assert!(finds.is_open(a));
    }

    #[test]
    fn reopening_searches_the_kept_query() {
        let a = TabId::new();
        let mut finds = Finds::default();
        finds.open(a);
        finds.set_query(a, "a");
        finds.close(a);
        assert_eq!(finds.get(a).map(|f| f.query.as_str()), Some("a"));
        assert_eq!(finds.open(a).map(|r| r.query), Some("a".into()));
        assert_eq!(finds.open(a), None);
    }

    #[test]
    fn each_tab_keeps_its_own_query() {
        let (a, b) = (TabId::new(), TabId::new());
        let mut finds = Finds::default();
        finds.open(a);
        finds.set_query(a, "one");
        finds.open(b);
        finds.set_query(b, "two");
        assert_eq!(finds.get(a).map(|f| f.query.as_str()), Some("one"));
        assert_eq!(finds.get(b).map(|f| f.query.as_str()), Some("two"));
        finds.retain(|t| t != a);
        assert!(finds.get(a).is_none());
    }

    #[test]
    fn labels() {
        let a = TabId::new();
        let mut finds = Finds::default();
        finds.open(a);
        assert_eq!(finds.get(a).map(TabFind::label), Some(String::new()));
        finds.set_query(a, "a");
        assert_eq!(finds.get(a).map(TabFind::label), Some(String::new()));
        assert!(finds.set_count(
            a,
            FindCount {
                active: 3,
                total: 12
            }
        ));
        assert_eq!(finds.get(a).map(TabFind::label), Some("3 of 12".into()));
        finds.set_count(a, FindCount::default());
        assert_eq!(finds.get(a).map(TabFind::label), Some("No matches".into()));
    }

    #[test]
    fn counts_are_ignored_while_closed() {
        let a = TabId::new();
        let mut finds = Finds::default();
        finds.open(a);
        finds.set_query(a, "a");
        finds.close(a);
        assert!(!finds.set_count(
            a,
            FindCount {
                active: 1,
                total: 1
            }
        ));
    }
}
