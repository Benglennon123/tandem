//! Essentials: the window's grid of tiles above every space.
//!
//! The grid comes in two shapes, 4 by 2 or 3 by 3, and holds no more than one
//! full grid. Essentials are the same in every space of a window. They behave like pinned
//! tabs: each remembers its page, closing one unloads it, and the return marker
//! shows when it has wandered off. Any space may show one: it becomes that
//! space's active tab without leaving the grid. Agent tabs never become
//! Essentials. See ADR 0013.

use tandem_core::TabId;

use super::{Browser, EssentialsShape, Section};
use crate::UiMacError;

/// Most tiles any grid shape holds: 3 by 3.
pub const MAX_ESSENTIALS: usize = 9;

impl Browser {
    /// The grid's shape.
    #[must_use]
    pub fn essentials_shape(&self) -> EssentialsShape {
        self.essentials_shape
    }

    /// Most Essentials the grid's shape holds.
    #[must_use]
    pub fn essentials_capacity(&self) -> usize {
        self.essentials_shape.capacity()
    }

    /// True when the grid has no empty slot left.
    #[must_use]
    pub fn essentials_full(&self) -> bool {
        self.essentials.len() >= self.essentials_capacity()
    }

    /// Changes the grid's shape. Tiles that no longer fit leave the grid, last
    /// first, for the top of the active space's pinned tabs, so none is lost.
    /// Returns the tabs that left.
    pub fn set_essentials_shape(&mut self, shape: EssentialsShape) -> Vec<TabId> {
        self.essentials_shape = shape;
        let mut left = Vec::new();
        while self.essentials.len() > shape.capacity() {
            let Some(&tab) = self.essentials.last() else {
                break;
            };
            if self.move_to(tab, Section::Pinned, 0).is_err() {
                break;
            }
            left.push(tab);
        }
        if !left.is_empty() {
            tracing::debug!(count = left.len(), "essentials left a smaller grid");
        }
        left
    }

    /// The window's Essentials, in grid order.
    #[must_use]
    pub fn essentials(&self) -> &[TabId] {
        &self.essentials
    }

    /// True when `tab` is one of the window's Essentials.
    #[must_use]
    pub fn is_essential(&self, tab: TabId) -> bool {
        self.essentials.contains(&tab)
    }

    /// True when `tab` may join the Essentials now: a human tab, not one already,
    /// with room in the grid.
    #[must_use]
    pub fn can_add_essential(&self, tab: TabId) -> bool {
        self.tab(tab).is_some_and(|t| t.agent.is_none())
            && !self.is_essential(tab)
            && !self.essentials_full()
    }

    /// Moves a tab into the Essentials at `index`, clamped to the grid, or
    /// reorders it there if it is one already. It keeps showing in the space that
    /// shows it now. Returns false when nothing moved: an agent's tab, or a full grid.
    pub fn add_essential(&mut self, tab: TabId, index: usize) -> Result<bool, UiMacError> {
        let t = self.tab(tab).ok_or(UiMacError::UnknownTab(tab))?;
        if t.agent.is_some() {
            return Ok(false);
        }
        if let Some(from) = self.essentials.iter().position(|e| *e == tab) {
            self.essentials.remove(from);
            let at = index.min(self.essentials.len());
            self.essentials.insert(at, tab);
            return Ok(from != at);
        }
        if self.essentials_full() {
            return Ok(false);
        }
        let home = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        // Out of its section, but still the space's tab: keep it shown, split and recent.
        let split = self.spaces[home].split_of(tab);
        self.spaces[home].remove(tab);
        if let Some(split) = split {
            self.spaces[home].splits.push(split);
        }
        let at = index.min(self.essentials.len());
        self.essentials.insert(at, tab);
        self.placed(tab, Section::Essentials);
        tracing::debug!(%tab, at, "tab added to essentials");
        Ok(true)
    }

    /// Moves an Essential out of the grid to the top of the active space's tabs,
    /// as "Remove from Essentials" does. Returns false for a tab that is not one.
    pub fn remove_essential(&mut self, tab: TabId) -> Result<bool, UiMacError> {
        if !self.is_essential(tab) {
            return Ok(false);
        }
        self.move_to(tab, Section::Tabs, 0)?;
        tracing::debug!(%tab, "tab removed from essentials");
        Ok(true)
    }

    /// Opens a new tab at the end of the Essentials without showing it, as session
    /// restore does. Returns `None` when the grid is full.
    pub fn add_essential_page(
        &mut self,
        url: impl Into<String>,
        title: impl Into<String>,
    ) -> Option<TabId> {
        if self.essentials_full() {
            return None;
        }
        let tab = super::Tab::new(url, title);
        let id = tab.id;
        self.essentials.push(id);
        self.tabs.insert(id, tab);
        self.placed(id, Section::Essentials);
        Some(id)
    }

    /// Adds a tab to the Essentials, or takes it out if it is one. Returns true
    /// when it changed.
    pub fn toggle_essential(&mut self, tab: TabId) -> Result<bool, UiMacError> {
        if self.is_essential(tab) {
            self.remove_essential(tab)
        } else {
            self.add_essential(tab, usize::MAX)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::CloseOutcome;
    use super::*;

    fn browser_with(n: usize) -> (Browser, Vec<TabId>) {
        let mut b = Browser::default();
        let ids = (0..n)
            .map(|i| b.open_tab(format!("https://site{i}.test/"), format!("Site {i}")))
            .collect();
        (b, ids)
    }

    #[test]
    fn essentials_show_in_every_space_and_remember_their_page() {
        let (mut b, ids) = browser_with(2);
        let work = b.add_space("Work");
        assert_eq!(b.add_essential(ids[0], 0), Ok(true));
        assert_eq!(b.essentials(), &[ids[0]]);
        assert_eq!(b.position(ids[0]), Some((Section::Essentials, 0)));
        assert!(!b.active_space().tabs().contains(&ids[0]));
        assert_eq!(
            b.tab(ids[0]).unwrap().pinned_url.as_deref(),
            Some("https://site0.test/")
        );
        b.switch_space(1);
        b.activate(ids[0]).unwrap();
        assert_eq!(b.active_space().id(), work, "showing one keeps you here");
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[0]));
        b.set_url(ids[0], "https://elsewhere.test/").unwrap();
        assert!(b.tab(ids[0]).unwrap().left_pinned_page());
        assert_eq!(b.move_to_space(ids[0], b.spaces()[0].id()), Ok(()));
        assert!(b.is_essential(ids[0]));
    }

    #[test]
    fn closing_an_essential_unloads_it_and_shows_the_next_tab() {
        let (mut b, ids) = browser_with(2);
        b.add_essential(ids[1], 0).unwrap();
        b.activate(ids[1]).unwrap();
        b.set_url(ids[1], "https://away.test/").unwrap();
        assert_eq!(b.close_tab(ids[1]), Ok(CloseOutcome::Unloaded));
        assert!(b.is_essential(ids[1]));
        assert_eq!(b.tab(ids[1]).unwrap().url, "https://site1.test/");
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[0]));
    }

    #[test]
    fn agent_tabs_never_join_and_the_grid_has_a_limit() {
        let mut b = Browser::default();
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        assert_eq!(b.add_essential(agent, 0), Ok(false));
        b.move_to(agent, Section::Essentials, 0).unwrap();
        assert!(b.essentials().is_empty());
        assert!(!b.can_add_essential(agent));
        let cap = b.essentials_capacity();
        assert_eq!(cap, 8, "4 by 2 by default");
        let tabs: Vec<TabId> = (0..=cap)
            .map(|i| b.open_tab(format!("https://e{i}.test/"), ""))
            .collect();
        for t in &tabs[..cap] {
            assert_eq!(b.add_essential(*t, usize::MAX), Ok(true));
        }
        assert!(b.essentials_full());
        let last = tabs[cap];
        assert!(!b.can_add_essential(last));
        assert_eq!(b.add_essential(last, 0), Ok(false));
        assert_eq!(b.position(last), Some((Section::Tabs, 0)));
    }

    #[test]
    fn a_smaller_shape_sends_the_extra_tiles_to_pinned() {
        let (mut b, ids) = browser_with(MAX_ESSENTIALS);
        assert!(
            b.set_essentials_shape(EssentialsShape::ThreeByThree)
                .is_empty()
        );
        for t in &ids {
            assert_eq!(b.add_essential(*t, usize::MAX), Ok(true));
        }
        assert!(b.essentials_full());
        let left = b.set_essentials_shape(EssentialsShape::FourByTwo);
        assert_eq!(left, vec![ids[8]]);
        assert_eq!(b.essentials(), &ids[..8]);
        assert_eq!(b.active_space().pinned(), &[ids[8]]);
        assert!(
            b.tab(ids[8]).unwrap().pinned_url.is_some(),
            "keeps its page"
        );
        assert!(
            b.set_essentials_shape(EssentialsShape::ThreeByThree)
                .is_empty()
        );
        assert!(!b.essentials_full(), "room for one more");
    }

    #[test]
    fn reorder_and_remove() {
        let (mut b, ids) = browser_with(3);
        for t in &ids {
            b.add_essential(*t, usize::MAX).unwrap();
        }
        assert_eq!(b.add_essential(ids[2], 0), Ok(true));
        assert_eq!(b.essentials(), &[ids[2], ids[0], ids[1]]);
        assert_eq!(b.add_essential(ids[2], 0), Ok(false), "already there");
        assert_eq!(b.remove_essential(ids[0]), Ok(true));
        assert_eq!(b.active_space().tabs(), &[ids[0]]);
        assert_eq!(b.tab(ids[0]).unwrap().pinned_url, None);
        assert_eq!(b.remove_essential(ids[0]), Ok(false));
        b.move_to(ids[1], Section::Pinned, 0).unwrap();
        assert_eq!(b.active_space().pinned(), &[ids[1]]);
        assert!(
            b.tab(ids[1]).unwrap().pinned_url.is_some(),
            "keeps its page"
        );
        assert_eq!(b.essentials(), &[ids[2]]);
    }

    #[test]
    fn leaving_the_grid_lets_go_of_other_spaces() {
        let (mut b, ids) = browser_with(1);
        b.add_essential(ids[0], 0).unwrap();
        let work = b.add_space("Work");
        let w = b
            .add_tab(work, Section::Tabs, "https://w.test/", "", false)
            .unwrap();
        b.switch_space(1);
        b.activate(ids[0]).unwrap();
        b.switch_space(0);
        b.remove_essential(ids[0]).unwrap();
        let ws = b.space(work).unwrap();
        assert_eq!(ws.active(), Some(w));
        assert!(!ws.recent().contains(&ids[0]));
        assert_eq!(b.active_space().active(), Some(ids[0]));
    }

    #[test]
    fn number_keys_and_cycling_count_essentials_first() {
        let (mut b, ids) = browser_with(3);
        b.add_essential(ids[2], 0).unwrap();
        assert_eq!(b.sidebar_order(), vec![ids[2], ids[0], ids[1]]);
        assert_eq!(b.select_number(1), Some(ids[2]));
        assert_eq!(b.select_number(9), Some(ids[1]));
        assert_eq!(b.cycle_tab(true), Some(ids[2]), "wraps to the grid");
    }

    #[test]
    fn ctrl_tab_includes_essentials_shown_in_this_space() {
        let (mut b, ids) = browser_with(2);
        b.add_essential(ids[0], 0).unwrap();
        b.activate(ids[0]).unwrap();
        b.activate(ids[1]).unwrap();
        assert_eq!(b.cycle_recent(true), Some(ids[0]));
        b.end_cycle();
        assert_eq!(b.active_space().recent()[0], ids[0]);
    }

    #[test]
    fn removed_essential_reopens_in_the_grid() {
        let (mut b, ids) = browser_with(2);
        b.add_essential(ids[0], 0).unwrap();
        b.close(ids[0]).unwrap();
        assert!(b.essentials().is_empty());
        assert_eq!(b.reopen_closed(), Some(ids[0]));
        assert_eq!(b.essentials(), &[ids[0]]);
        let copy = b.duplicate(ids[0]).unwrap();
        assert_eq!(b.position(copy), Some((Section::Tabs, 0)));
    }
}
