//! Which loading tabs show a spinner on their sidebar row.
//!
//! A tab whose page was let go, by idle unloading or on restore, loads it again
//! on its own: under the resting pointer (ADR 0070), or when selected, with its
//! last frame covering the page. The human asked for nothing to load, so its row
//! stays still. Once that reload ends, the tab spins again for loads they start.

use std::collections::HashMap;

use tandem_core::TabId;

/// Where a quiet tab is in getting its page back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Quiet {
    /// No page. The next load is the page coming back.
    Resting,
    /// The page is coming back.
    Reloading,
}

/// The tabs whose loads stay off their sidebar row.
#[derive(Debug, Default)]
pub struct RowSpinners {
    quiet: HashMap<TabId, Quiet>,
}

impl RowSpinners {
    /// `tab` let go of its page. Its next load brings it back quietly.
    pub fn rested(&mut self, tab: TabId) {
        self.quiet.insert(tab, Quiet::Resting);
    }

    /// `tab`'s page started or stopped loading.
    pub fn loading(&mut self, tab: TabId, loading: bool) {
        match (self.quiet.get(&tab), loading) {
            (Some(Quiet::Resting), true) => {
                self.quiet.insert(tab, Quiet::Reloading);
            }
            (Some(Quiet::Reloading), false) => {
                self.quiet.remove(&tab);
            }
            _ => {}
        }
    }

    /// `tab` closed.
    pub fn forget(&mut self, tab: TabId) {
        self.quiet.remove(&tab);
    }

    /// Whether `tab`'s row shows a spinner while its page is `loading`.
    #[must_use]
    pub fn shows(&self, tab: TabId, loading: bool) -> bool {
        loading && !self.quiet.contains_key(&tab)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_spins_while_it_loads() {
        let mut s = RowSpinners::default();
        let tab = TabId::new();
        s.loading(tab, true);
        assert!(s.shows(tab, true));
        s.loading(tab, false);
        assert!(!s.shows(tab, false));
    }

    #[test]
    fn a_page_coming_back_stays_still_then_spins_again() {
        let mut s = RowSpinners::default();
        let tab = TabId::new();
        s.rested(tab);
        s.loading(tab, true);
        assert!(!s.shows(tab, true));
        s.loading(tab, false);
        s.loading(tab, true);
        assert!(s.shows(tab, true));
    }

    #[test]
    fn a_tab_let_go_mid_load_stays_still() {
        let mut s = RowSpinners::default();
        let tab = TabId::new();
        s.loading(tab, true);
        s.rested(tab);
        assert!(!s.shows(tab, true));
    }

    #[test]
    fn a_stop_before_the_reload_keeps_it_quiet() {
        let mut s = RowSpinners::default();
        let tab = TabId::new();
        s.rested(tab);
        s.loading(tab, false);
        s.loading(tab, true);
        assert!(!s.shows(tab, true));
    }

    #[test]
    fn a_closed_tab_is_forgotten() {
        let mut s = RowSpinners::default();
        let tab = TabId::new();
        s.rested(tab);
        s.forget(tab);
        assert!(s.shows(tab, true));
    }
}
