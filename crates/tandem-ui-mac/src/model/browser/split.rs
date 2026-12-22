//! Split view on the browser: pairing tabs, swapping and focusing panes.
//!
//! The pair itself and its geometry live in [`crate::model::split`]. The rules:
//! both tabs belong to the same space (an Essential counts as the active
//! space's), two agent tabs never share a sheet, a tab sits in one split at a
//! time, and the space's active tab is the focused pane.

use tandem_core::TabId;

use super::Browser;
use crate::UiMacError;
use crate::model::split::{SplitPair, SplitPane};

impl Browser {
    /// The split holding `tab`, in the space it belongs to.
    #[must_use]
    pub fn split_of(&self, tab: TabId) -> Option<SplitPair> {
        let index = self.space_index_of(tab)?;
        self.spaces[index].split_of(tab)
    }

    /// The split showing now: the one holding the active tab. A split whose
    /// tabs are both off screen is kept, but does not show.
    #[must_use]
    pub fn active_split(&self) -> Option<SplitPair> {
        let tab = self.active_space().active?;
        self.active_space().split_of(tab)
    }

    /// True when two tabs may share the sheet: different tabs, not both an agent's.
    pub(super) fn can_pair(&self, a: TabId, b: TabId) -> bool {
        let agent = |t: TabId| self.tab(t).is_some_and(|t| t.agent.is_some());
        a != b && !(agent(a) && agent(b))
    }

    /// The tab "Open in split view" would put beside `tab`: the tab showing, if
    /// that is another one, else the next tab in sidebar order, wrapping round.
    #[must_use]
    pub fn split_partner(&self, tab: TabId) -> Option<TabId> {
        let index = self.space_index_of(tab)?;
        let space = &self.spaces[index];
        if let Some(active) = space.active
            && self.can_pair(tab, active)
        {
            return Some(active);
        }
        let order: Vec<TabId> = self
            .essentials
            .of(space.profile)
            .iter()
            .copied()
            .chain(space.ordered())
            .collect();
        let at = order.iter().position(|t| *t == tab)?;
        let n = order.len();
        (1..n)
            .map(|step| order[(at + step) % n])
            .find(|t| self.can_pair(tab, *t))
    }

    /// Shows `left` and `right` side by side, ending any split either was in.
    /// Switches to their space. The active tab keeps focus if it is one of
    /// them, otherwise `right` takes it.
    pub fn split(&mut self, left: TabId, right: TabId) -> Result<SplitPair, UiMacError> {
        let index = self
            .space_index_of(left)
            .ok_or(UiMacError::UnknownTab(left))?;
        if self.tab(right).is_none() {
            return Err(UiMacError::UnknownTab(right));
        }
        if !self.shows_in(index, right) || !self.can_pair(left, right) {
            return Err(UiMacError::NoSplitPartner(left));
        }
        let pair = SplitPair::new(left, right);
        self.active_space = index;
        let space = &mut self.spaces[index];
        space.add_split(pair);
        if !space.active.is_some_and(|a| pair.contains(a)) {
            space.set_active(Some(right));
        }
        tracing::debug!(%left, %right, "tabs split");
        Ok(pair)
    }

    /// Opens `tab` in split view with [`Browser::split_partner`]. The tab
    /// showing stays on the left.
    pub fn split_with_partner(&mut self, tab: TabId) -> Result<SplitPair, UiMacError> {
        let partner = self
            .split_partner(tab)
            .ok_or(UiMacError::NoSplitPartner(tab))?;
        let active = self.active_space().active;
        if active == Some(partner) {
            self.split(partner, tab)
        } else {
            self.split(tab, partner)
        }
    }

    /// Ends the split holding `tab`. Both tabs stay open, and the active one
    /// fills the sheet. True if there was a split.
    pub fn unsplit(&mut self, tab: TabId) -> bool {
        let Some(index) = self.space_index_of(tab) else {
            return false;
        };
        let ended = self.spaces[index].unsplit(tab);
        if ended {
            tracing::debug!(%tab, "split ended");
        }
        ended
    }

    /// Splits the active tab with its partner, or ends its split. Returns the
    /// split now showing.
    pub fn toggle_split(&mut self) -> Option<SplitPair> {
        let tab = self.active_space().active?;
        if self.unsplit(tab) {
            return None;
        }
        self.split_with_partner(tab).ok()
    }

    /// Trades the panes of the split holding `tab`. Focus stays on its tab.
    pub fn swap_split(&mut self, tab: TabId) -> Option<SplitPair> {
        let index = self.space_index_of(tab)?;
        let pair = self.spaces[index].split_of(tab)?.swapped();
        self.spaces[index].replace_split(tab, pair);
        Some(pair)
    }

    /// Sets the left pane's share of the split holding `tab`. Held between the limits.
    pub fn set_split_ratio(&mut self, tab: TabId, ratio: f64) -> Option<SplitPair> {
        let index = self.space_index_of(tab)?;
        let mut pair = self.spaces[index].split_of(tab)?;
        pair.set_ratio(ratio);
        self.spaces[index].replace_split(tab, pair);
        Some(pair)
    }

    /// Focuses one pane of the split showing: its tab becomes the active tab.
    pub fn focus_pane(&mut self, pane: SplitPane) -> Option<TabId> {
        let tab = self.active_split()?.tab(pane);
        self.spaces[self.active_space].set_active(Some(tab));
        Some(tab)
    }

    /// Focuses the pane that does not have focus.
    pub fn focus_other_pane(&mut self) -> Option<TabId> {
        let active = self.active_space().active?;
        let pane = self.active_split()?.pane_of(active)?;
        self.focus_pane(pane.other())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::browser::Section;

    fn three() -> (Browser, TabId, TabId, TabId) {
        let mut b = Browser::new("Home");
        let x = b.open_tab("https://a.test/", "A");
        let y = b.open_tab("https://b.test/", "B");
        let z = b.open_tab("https://c.test/", "C");
        (b, x, y, z)
    }

    #[test]
    fn toggling_splits_the_active_tab_with_the_next_and_back() {
        let (mut b, x, y, _) = three();
        b.activate(x).unwrap();
        let pair = b.toggle_split().unwrap();
        assert_eq!(pair.tabs(), [x, y]);
        assert_eq!(b.active_split(), Some(pair));
        assert_eq!(b.active_tab().map(|t| t.id), Some(x));
        assert_eq!(b.toggle_split(), None);
        assert_eq!(b.active_split(), None);
        assert_eq!(b.active_tab().map(|t| t.id), Some(x));
    }

    #[test]
    fn the_last_tab_wraps_round_to_the_first() {
        let (mut b, x, _, z) = three();
        assert_eq!(b.split_partner(z), Some(x));
        assert_eq!(b.toggle_split().unwrap().tabs(), [z, x]);
    }

    #[test]
    fn a_menu_split_puts_the_shown_tab_left() {
        let (mut b, x, _, z) = three();
        b.activate(x).unwrap();
        assert_eq!(b.split_partner(z), Some(x));
        let pair = b.split_with_partner(z).unwrap();
        assert_eq!(pair.tabs(), [x, z]);
        assert_eq!(b.active_tab().map(|t| t.id), Some(x));
    }

    #[test]
    fn a_lone_tab_has_no_partner() {
        let mut b = Browser::new("Home");
        let x = b.open_tab("https://a.test/", "A");
        assert_eq!(b.split_partner(x), None);
        assert_eq!(b.toggle_split(), None);
        assert!(matches!(
            b.split_with_partner(x),
            Err(UiMacError::NoSplitPartner(_))
        ));
    }

    #[test]
    fn a_human_tab_splits_with_an_agent_tab_but_agents_never_pair() {
        let mut b = Browser::new("Home");
        let mine = b.open_tab("https://a.test/", "A");
        let one = b.open_agent_tab("claude", "https://b.test/", "");
        let two = b.open_agent_tab("claude", "https://c.test/", "");
        assert!(b.split(mine, one).is_ok());
        assert!(matches!(
            b.split(one, two),
            Err(UiMacError::NoSplitPartner(_))
        ));
        assert_eq!(b.split_partner(two), Some(mine));
    }

    #[test]
    fn a_tab_sits_in_one_split_at_a_time() {
        let (mut b, x, y, z) = three();
        b.split(x, y).unwrap();
        b.split(z, y).unwrap();
        assert_eq!(b.split_of(x), None);
        assert_eq!(b.split_of(y).unwrap().tabs(), [z, y]);
        assert_eq!(b.active_space().splits().len(), 1);
        assert!(b.split(x, x).is_err());
    }

    #[test]
    fn tabs_of_different_spaces_do_not_split() {
        let (mut b, x, ..) = three();
        let work = b.add_space("Work");
        let w = b
            .add_tab(work, Section::Tabs, "https://w.test/", "W", false)
            .unwrap();
        assert!(matches!(b.split(x, w), Err(UiMacError::NoSplitPartner(_))));
        assert!(matches!(
            b.split(x, TabId::new()),
            Err(UiMacError::UnknownTab(_))
        ));
    }

    #[test]
    fn showing_another_tab_hides_the_split_and_coming_back_shows_it() {
        let (mut b, x, y, z) = three();
        let pair = b.split(x, y).unwrap();
        b.activate(z).unwrap();
        assert_eq!(b.active_split(), None);
        b.activate(y).unwrap();
        assert_eq!(b.active_split(), Some(pair));
    }

    #[test]
    fn focus_moves_between_panes() {
        let (mut b, x, y, _) = three();
        b.split(x, y).unwrap();
        b.activate(x).unwrap();
        assert_eq!(b.focus_other_pane(), Some(y));
        assert_eq!(b.active_tab().map(|t| t.id), Some(y));
        assert_eq!(b.focus_pane(SplitPane::Left), Some(x));
        assert_eq!(b.active_tab().map(|t| t.id), Some(x));
    }

    #[test]
    fn swapping_keeps_focus_on_the_same_tab() {
        let (mut b, x, y, _) = three();
        b.split(x, y).unwrap();
        b.activate(x).unwrap();
        b.set_split_ratio(x, 0.3).unwrap();
        let swapped = b.swap_split(y).unwrap();
        assert_eq!(swapped.tabs(), [y, x]);
        assert!((swapped.ratio() - 0.3).abs() < 1e-9);
        assert_eq!(b.active_tab().map(|t| t.id), Some(x));
        assert_eq!(b.swap_split(TabId::new()), None);
    }

    #[test]
    fn closing_one_side_unsplits_and_its_mate_fills_the_sheet() {
        let (mut b, x, y, z) = three();
        b.split(x, z).unwrap();
        b.activate(x).unwrap();
        b.close_tab(x).unwrap();
        assert_eq!(b.active_tab().map(|t| t.id), Some(z));
        assert_eq!(b.split_of(z), None);
        assert_eq!(b.active_split(), None);
        assert!(b.tab(y).is_some());
    }

    #[test]
    fn closing_the_unfocused_side_keeps_focus() {
        let (mut b, x, y, _) = three();
        b.split(x, y).unwrap();
        b.activate(x).unwrap();
        b.close_tab(y).unwrap();
        assert_eq!(b.active_tab().map(|t| t.id), Some(x));
        assert_eq!(b.split_of(x), None);
    }

    #[test]
    fn unloading_a_pinned_side_unsplits() {
        let (mut b, x, y, _) = three();
        b.set_pinned(x, true).unwrap();
        b.split(x, y).unwrap();
        b.activate(x).unwrap();
        b.close_tab(x).unwrap();
        assert!(b.tab(x).is_some(), "a pinned tab stays");
        assert_eq!(b.split_of(y), None);
        assert_eq!(b.active_tab().map(|t| t.id), Some(y));
    }

    #[test]
    fn moving_a_side_to_another_space_unsplits() {
        let (mut b, x, y, _) = three();
        let work = b.add_space("Work");
        b.split(x, y).unwrap();
        b.move_to_space(y, work).unwrap();
        assert_eq!(b.split_of(x), None);
        assert_eq!(b.split_of(y), None);
    }

    #[test]
    fn reordering_and_pinning_a_side_keeps_the_split() {
        let (mut b, x, y, _) = three();
        let pair = b.split(x, y).unwrap();
        b.set_pinned(y, true).unwrap();
        assert_eq!(b.split_of(x), Some(pair));
        b.add_essential(x, 0).unwrap();
        assert_eq!(b.split_of(y), Some(pair));
    }
}
