//! Essentials: a grid of tiles above every space, one grid per profile.
//!
//! The grid is a square that grows with its tiles, up to 4 by 4. Each profile
//! has its own grid, and every space shows the grid of its profile, so a Work
//! space and a Personal space never share tiles. An Essential loads in its
//! grid's profile. Essentials behave like pinned tabs: each remembers its page,
//! closing one unloads it, and the return marker shows when it has wandered
//! off. Any space of its profile may show one: it becomes that space's active
//! tab without leaving the grid. Agent tabs never become Essentials.

use tandem_core::{SessionId, TabId};

use super::{Browser, Section};
use crate::UiMacError;

/// Most tiles the grid holds: 4 by 2 at the default width. A saved session with
/// more pins the rest.
pub const MAX_ESSENTIALS: usize = 8;

/// Every profile's grid, by profile. `None` is Default. A profile with no tiles
/// may have no entry.
#[derive(Debug, Clone, Default)]
pub(super) struct Grids(Vec<(Option<SessionId>, Vec<TabId>)>);

impl Grids {
    /// The grid of a profile, in order. Empty when it has none.
    pub(super) fn of(&self, profile: Option<SessionId>) -> &[TabId] {
        self.0
            .iter()
            .find(|(p, _)| *p == profile)
            .map_or(&[], |(_, grid)| grid.as_slice())
    }

    /// The grid of a profile, made empty if it has none yet.
    pub(super) fn of_mut(&mut self, profile: Option<SessionId>) -> &mut Vec<TabId> {
        let at = match self.0.iter().position(|(p, _)| *p == profile) {
            Some(at) => at,
            None => {
                self.0.push((profile, Vec::new()));
                self.0.len() - 1
            }
        };
        &mut self.0[at].1
    }

    /// The profile whose grid holds `tab`, and its slot there.
    pub(super) fn find(&self, tab: TabId) -> Option<(Option<SessionId>, usize)> {
        self.0
            .iter()
            .find_map(|(profile, grid)| grid.iter().position(|t| *t == tab).map(|i| (*profile, i)))
    }

    /// True when any grid holds `tab`.
    pub(super) fn contains(&self, tab: TabId) -> bool {
        self.find(tab).is_some()
    }

    /// Takes `tab` out of its grid. Returns its profile and slot.
    pub(super) fn remove(&mut self, tab: TabId) -> Option<(Option<SessionId>, usize)> {
        let (profile, slot) = self.find(tab)?;
        self.of_mut(profile).remove(slot);
        Some((profile, slot))
    }

    /// Every grid with tiles, as (profile, tiles), Default first.
    pub(super) fn all(&self) -> impl Iterator<Item = (Option<SessionId>, &[TabId])> {
        let mut grids: Vec<_> = self
            .0
            .iter()
            .filter(|(_, grid)| !grid.is_empty())
            .map(|(p, grid)| (*p, grid.as_slice()))
            .collect();
        grids.sort_by_key(|(p, _)| p.is_some());
        grids.into_iter()
    }
}

impl Browser {
    /// True when a profile's grid has no empty slot left.
    pub(super) fn grid_full(&self, profile: Option<SessionId>) -> bool {
        self.essentials.of(profile).len() >= MAX_ESSENTIALS
    }

    /// The Essentials the active space shows: its profile's grid, in order.
    #[must_use]
    pub fn essentials(&self) -> &[TabId] {
        self.essentials.of(self.active_space().profile)
    }

    /// A profile's Essentials, in grid order. `None` is Default.
    #[must_use]
    pub fn essentials_of(&self, profile: Option<SessionId>) -> &[TabId] {
        self.essentials.of(profile)
    }

    /// Every profile's Essentials, Default's grid first.
    pub fn all_essentials(&self) -> impl Iterator<Item = TabId> + '_ {
        self.essentials
            .all()
            .flat_map(|(_, grid)| grid.iter().copied())
    }

    /// True when `tab` is in any profile's Essentials.
    #[must_use]
    pub fn is_essential(&self, tab: TabId) -> bool {
        self.essentials.contains(tab)
    }

    /// True when `tab` may join the Essentials now: a human tab, not one already,
    /// with room in the grid of the profile it loads in.
    #[must_use]
    pub fn can_add_essential(&self, tab: TabId) -> bool {
        self.tab(tab).is_some_and(|t| t.agent.is_none())
            && !self.is_essential(tab)
            && !self.grid_full(self.profile_of(tab))
    }

    /// Moves a tab into the Essentials at `index`, clamped to the grid, or
    /// reorders it there if it is one already. It keeps showing in the space that
    /// shows it now. Returns false when nothing moved: an agent's tab, or a full grid.
    pub fn add_essential(&mut self, tab: TabId, index: usize) -> Result<bool, UiMacError> {
        let t = self.tab(tab).ok_or(UiMacError::UnknownTab(tab))?;
        if t.agent.is_some() {
            return Ok(false);
        }
        if let Some((profile, from)) = self.essentials.find(tab) {
            let grid = self.essentials.of_mut(profile);
            grid.remove(from);
            let at = index.min(grid.len());
            grid.insert(at, tab);
            return Ok(from != at);
        }
        let home = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        // It joins the grid of the profile it loads in now.
        let profile = self.spaces[home].profile;
        if self.grid_full(profile) {
            return Ok(false);
        }
        // Out of its section, but still the space's tab: keep it shown, split and recent.
        let split = self.spaces[home].split_of(tab);
        self.spaces[home].remove(tab);
        if let Some(split) = split {
            self.spaces[home].splits.push(split);
        }
        let grid = self.essentials.of_mut(profile);
        let at = index.min(grid.len());
        grid.insert(at, tab);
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

    /// Opens a new tab at the end of the active space's Essentials without
    /// showing it, as an import does. Returns `None` when the grid is full.
    pub fn add_essential_page(
        &mut self,
        url: impl Into<String>,
        title: impl Into<String>,
    ) -> Option<TabId> {
        self.add_essential_page_to(self.active_space().profile, url, title)
    }

    /// Opens a new tab at the end of a profile's Essentials without showing it,
    /// as session restore does. Returns `None` when the grid is full.
    pub fn add_essential_page_to(
        &mut self,
        profile: Option<SessionId>,
        url: impl Into<String>,
        title: impl Into<String>,
    ) -> Option<TabId> {
        if self.grid_full(profile) {
            return None;
        }
        let tab = super::Tab::new(url, title);
        let id = tab.id;
        self.essentials.of_mut(profile).push(id);
        self.tabs.insert(id, tab);
        self.placed(id, Section::Essentials);
        Some(id)
    }

    /// Removes an Essential for good, with nothing to reopen, as the welcome does
    /// when a site it just added is unpicked. False for a tab that is not one.
    pub fn drop_essential_page(&mut self, tab: TabId) -> bool {
        self.is_essential(tab) && self.take_out(tab).is_ok()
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
        let cap = MAX_ESSENTIALS;
        let tabs: Vec<TabId> = (0..=cap)
            .map(|i| b.open_tab(format!("https://e{i}.test/"), ""))
            .collect();
        for t in &tabs[..cap] {
            assert_eq!(b.add_essential(*t, usize::MAX), Ok(true));
        }
        assert_eq!(b.essentials().len(), MAX_ESSENTIALS);
        let last = tabs[cap];
        assert!(!b.can_add_essential(last));
        assert_eq!(b.add_essential(last, 0), Ok(false));
        assert_eq!(b.position(last), Some((Section::Tabs, 0)));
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

    #[test]
    fn a_dropped_essential_leaves_nothing_to_reopen() {
        let mut b = Browser::new("Personal");
        let (Some(keep), Some(drop)) = (
            b.add_essential_page("https://a.test/", "A"),
            b.add_essential_page("https://b.test/", "B"),
        ) else {
            panic!("the grid has room");
        };
        assert!(b.drop_essential_page(drop));
        assert!(!b.drop_essential_page(drop), "gone already");
        assert_eq!(b.essentials(), [keep]);
        assert_eq!(b.closed_count(), 0);
        assert!(b.active_tab().is_none(), "nothing was opened");
    }
}
