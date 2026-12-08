//! Which of a tab's entries Chromium's back/forward cache presumably still
//! holds, so a step there shows the live page at once and needs no picture.
//!
//! Chromium keeps the last pages a tab left, up to its cache size, and drops
//! the oldest first (`BackForwardCacheSize:cache_size`). A page comes out when
//! it is shown again, and every entry after a new page is cut. This follows
//! the same rules from the entries the tab commits. It can be wrong: a page may
//! not be cacheable, and memory pressure empties the cache. Then a step either
//! shows the old page until the new one paints, as without pictures, or shows
//! a picture for a frame over a page that was cached after all.

use std::collections::VecDeque;

use super::Entry;

/// A tab's entries the back/forward cache presumably holds.
#[derive(Debug, Clone, Default)]
pub struct Presumed {
    /// The cache's size per tab.
    size: usize,
    /// Pages left, oldest first.
    left: VecDeque<Entry>,
    /// The entry on show.
    current: Option<Entry>,
}

impl Presumed {
    /// A tab's cache holding at most `size` pages.
    #[must_use]
    pub fn new(size: usize) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }

    /// The tab committed `entry`, with `len` entries in its history now. A new
    /// page cuts every entry after it, so those go.
    pub fn committed(&mut self, entry: Entry, len: usize) {
        if let Some(left) = self.current.take()
            && !left.same(&entry)
        {
            self.left.retain(|e| e.index != left.index);
            self.left.push_back(left);
        }
        self.left
            .retain(|e| e.index < len && e.index != entry.index);
        while self.left.len() > self.size {
            self.left.pop_front();
        }
        self.current = Some(entry);
    }

    /// True when the cache presumably holds `entry`.
    #[must_use]
    pub fn holds(&self, entry: &Entry) -> bool {
        self.left.iter().any(|e| e.same(entry))
    }

    /// The entry on show, once one committed.
    #[must_use]
    pub fn current(&self) -> Option<&Entry> {
        self.current.as_ref()
    }

    /// Memory ran short: Chromium empties its cache.
    pub fn emptied(&mut self) {
        self.left.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(index: usize) -> Entry {
        Entry::new(index, &format!("https://a.example/{index}"))
    }

    /// A tab that opened pages 0 to `last` in turn.
    fn walked(size: usize, last: usize) -> Presumed {
        let mut p = Presumed::new(size);
        for i in 0..=last {
            p.committed(e(i), i + 1);
        }
        p
    }

    #[test]
    fn the_last_pages_left_are_held() {
        let p = walked(2, 5);
        assert!(p.holds(&e(4)) && p.holds(&e(3)));
        assert!(!p.holds(&e(2)) && !p.holds(&e(5)));
        assert_eq!(p.current(), Some(&e(5)));
    }

    #[test]
    fn a_walk_back_keeps_the_pages_it_leaves() {
        let mut p = walked(2, 5);
        p.committed(e(4), 6);
        // 4 is live now; 5 and 3 are held.
        assert!(p.holds(&e(5)) && p.holds(&e(3)) && !p.holds(&e(4)));
        p.committed(e(3), 6);
        p.committed(e(2), 6);
        // Two deep from 5: only the last two pages left are held.
        assert!(p.holds(&e(3)) && p.holds(&e(4)));
        assert!(!p.holds(&e(5)) && !p.holds(&e(1)));
    }

    #[test]
    fn a_new_page_cuts_the_entries_after_it() {
        let mut p = walked(6, 4);
        p.committed(e(2), 5);
        p.committed(Entry::new(3, "https://b.example/"), 4);
        assert!(p.holds(&e(2)) && p.holds(&e(1)));
        assert!(!p.holds(&e(3)) && !p.holds(&e(4)));
    }

    #[test]
    fn a_reload_leaves_nothing_and_pressure_empties_it() {
        let mut p = walked(2, 2);
        p.committed(e(2), 3);
        assert!(p.holds(&e(1)) && p.holds(&e(0)));
        p.emptied();
        assert!(!p.holds(&e(1)));
    }

    #[test]
    fn no_cache_holds_nothing() {
        let p = walked(0, 3);
        assert!(!p.holds(&e(2)));
    }
}
