//! Closing tabs, alone or in bulk, reopening them, and moving them between windows.
//!
//! Closed tabs go on a stack in batches. One close is a batch of one. "Clear",
//! "Close other tabs" and "Close tabs below" close a batch of many, so one
//! "Reopen closed tab" brings them all back where they were. Those three close
//! loose tabs only: a folder in the tab list is kept, as ADR 0045 says.

use std::time::SystemTime;

use tandem_core::TabId;

use super::super::folder::Folder;
use super::closed_list::ClosedBy;
use super::{Browser, FolderId, Section, SpaceId, Tab};
use crate::UiMacError;

/// Most close batches kept for reopening.
const CLOSED_LIMIT: usize = 64;

/// A closed tab and where it was, for reopening.
#[derive(Debug, Clone)]
pub(super) struct ClosedTab {
    pub(super) tab: Tab,
    pub(super) space: SpaceId,
    pub(super) section: Section,
    pub(super) index: usize,
    /// The folder it sat in, so reopening puts it back, making the folder again
    /// if it went away.
    pub(super) folder: Option<(FolderId, String)>,
    /// Who closed it: you, auto-archive or an agent.
    pub(super) by: ClosedBy,
    /// When it closed, by the wall clock, so the time survives a relaunch.
    pub(super) at: SystemTime,
}

/// Tabs closed together, in the order they were closed.
pub(super) type ClosedBatch = Vec<ClosedTab>;

/// What closing a tab did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseOutcome {
    /// The tab is gone. Reopen closed tab brings it back.
    Removed,
    /// The tab was pinned, so it stays in the sidebar, back on its pinned page,
    /// with its page dropped until it is shown again.
    Unloaded,
}

impl Browser {
    /// The tab to show once `tab` stops showing in the space at `index`: the one
    /// below it in sidebar order, Essentials first, or the one above when it was
    /// last. A human tab hands over to another human tab when there is one, so an
    /// agent's tab never comes forward just because yours went away.
    pub(super) fn successor(&self, index: usize, tab: TabId) -> Option<TabId> {
        let is_agent = |t: TabId| self.tabs.get(&t).is_some_and(Tab::in_agent_group);
        let kind = is_agent(tab);
        let space = self.spaces.get(index)?;
        let ordered: Vec<TabId> = self
            .essentials
            .of(space.profile)
            .iter()
            .copied()
            .chain(space.ordered())
            .collect();
        let pos = ordered.iter().position(|t| *t == tab)?;
        let same = |t: &&TabId| is_agent(**t) == kind;
        let below = ordered[pos + 1..].iter().find(same);
        let above = ordered[..pos].iter().rev().find(same);
        let any = ordered.iter().find(|t| **t != tab);
        below.or(above).or(any).copied()
    }

    /// Closes a tab as the human does: a pinned tab unloads and stays, any other
    /// tab is removed. See [`CloseOutcome`].
    pub fn close_tab(&mut self, tab: TabId) -> Result<CloseOutcome, UiMacError> {
        let (section, _) = self.position(tab).ok_or(UiMacError::UnknownTab(tab))?;
        if section.keeps_tabs() {
            self.unload(tab)?;
            Ok(CloseOutcome::Unloaded)
        } else {
            self.close(tab)?;
            Ok(CloseOutcome::Removed)
        }
    }

    /// Removes a tab from the sidebar, whatever its section. The tab below it becomes
    /// active, or the one above if it was last.
    pub fn close(&mut self, tab: TabId) -> Result<(), UiMacError> {
        let closed = self.take_out(tab)?;
        self.push_closed(vec![closed]);
        tracing::debug!(%tab, "tab closed");
        Ok(())
    }

    /// Removes several tabs as one batch, skipping unknown ones. Returns the tabs closed.
    pub fn close_many(&mut self, tabs: &[TabId]) -> Vec<TabId> {
        let batch: ClosedBatch = tabs.iter().filter_map(|t| self.take_out(*t).ok()).collect();
        let ids = batch.iter().map(|c| c.tab.id).collect();
        tracing::debug!(count = batch.len(), "tabs closed together");
        self.push_closed(batch);
        ids
    }

    pub(super) fn push_closed(&mut self, batch: ClosedBatch) {
        if batch.is_empty() {
            return;
        }
        self.closed.push(batch);
        if self.closed.len() > CLOSED_LIMIT {
            self.closed.remove(0);
        }
    }

    /// The tabs "Clear" closes: every loose tab in the clearable sections of
    /// the active space. Tabs in folders stay.
    #[must_use]
    pub fn clearable_tabs(&self) -> Vec<TabId> {
        let space = self.active_space();
        Section::ALL
            .into_iter()
            .filter(|s| s.clearable())
            .flat_map(|s| space.section(s).iter().copied())
            .filter(|t| space.folder_of(*t).is_none())
            .collect()
    }

    /// The tabs "Close tabs below" closes: loose clearable tabs after `tab` in
    /// sidebar order. Pinned tabs, agent tabs and tabs in folders are never among them.
    #[must_use]
    pub fn tabs_below(&self, tab: TabId) -> Vec<TabId> {
        let Some(space) = self.space_index_of(tab).map(|i| &self.spaces[i]) else {
            return Vec::new();
        };
        let after: Vec<TabId> = space.ordered().skip_while(|t| *t != tab).skip(1).collect();
        after
            .into_iter()
            .filter(|t| space.position(*t).is_some_and(|(s, _)| s.clearable()))
            .filter(|t| space.folder_of(*t).is_none())
            .collect()
    }

    /// The tabs "Close other tabs" closes: every loose clearable tab in `tab`'s
    /// space but it.
    #[must_use]
    pub fn other_tabs(&self, tab: TabId) -> Vec<TabId> {
        let Some(space) = self.space_index_of(tab).map(|i| &self.spaces[i]) else {
            return Vec::new();
        };
        Section::ALL
            .into_iter()
            .filter(|s| s.clearable())
            .flat_map(|s| space.section(s).iter().copied())
            .filter(|t| *t != tab && space.folder_of(*t).is_none())
            .collect()
    }

    /// Takes a tab out of its space or the Essentials, fixes the active tab, and
    /// returns what reopening needs.
    fn take_out(&mut self, tab: TabId) -> Result<ClosedTab, UiMacError> {
        let index = self
            .space_index_of(tab)
            .ok_or(UiMacError::UnknownTab(tab))?;
        let folder = self.spaces[index]
            .folder_of(tab)
            .and_then(|f| self.spaces[index].folder(f))
            .map(|f| (f.id, f.name.clone()));
        let (section, slot) = if let Some((_, slot)) = self.essentials.find(tab) {
            self.release(tab, None);
            self.essentials.remove(tab);
            (Section::Essentials, slot)
        } else {
            self.leave_space(index, tab)?
        };
        let data = self.tabs.remove(&tab).ok_or(UiMacError::UnknownTab(tab))?;
        Ok(ClosedTab {
            tab: data,
            space: self.spaces[index].id,
            section,
            index: slot,
            folder,
            by: ClosedBy::You,
            at: SystemTime::now(),
        })
    }

    /// Removes a tab from the space at `index`. If it was showing, its split
    /// mate or the next tab shows, see [`Browser::successor`].
    pub(super) fn leave_space(
        &mut self,
        index: usize,
        tab: TabId,
    ) -> Result<(Section, usize), UiMacError> {
        let mate = self.spaces[index].split_of(tab).and_then(|s| s.other(tab));
        let next = mate.or_else(|| self.successor(index, tab));
        let space = &mut self.spaces[index];
        let at = space.remove(tab).ok_or(UiMacError::UnknownTab(tab))?;
        space.forget(tab);
        if space.active == Some(tab) {
            space.set_active(next);
        }
        Ok(at)
    }

    /// Lets go of an Essential in every space but `keep`: a space showing it shows
    /// its next tab, and it leaves the recent lists. Call before it leaves the grid.
    pub(super) fn release(&mut self, tab: TabId, keep: Option<usize>) {
        for index in 0..self.spaces.len() {
            if Some(index) == keep {
                continue;
            }
            let mate = self.spaces[index].split_of(tab).and_then(|s| s.other(tab));
            self.spaces[index].unsplit(tab);
            if self.spaces[index].active == Some(tab) {
                let next = mate.or_else(|| self.successor(index, tab));
                self.spaces[index].set_active(next);
            }
            self.spaces[index].forget(tab);
        }
    }

    /// Takes a tab out of this window, to move it to another. Unlike [`Browser::close`],
    /// the tab cannot be reopened here. The neighbour below becomes active, as on close.
    pub fn detach(&mut self, tab: TabId) -> Result<Tab, UiMacError> {
        let closed = self.take_out(tab)?;
        tracing::debug!(%tab, "tab detached");
        Ok(closed.tab)
    }

    /// Adds a tab moved in from another window to the active space and shows it.
    /// Agent tabs join the agent group, others the end of the tab group.
    pub fn attach(&mut self, tab: Tab) -> TabId {
        let id = tab.id;
        let section = if tab.in_agent_group() {
            Section::Agents
        } else {
            Section::Tabs
        };
        self.list_mut(self.active_space, section).push(id);
        let space = &mut self.spaces[self.active_space];
        space.set_collapsed(section, false);
        space.set_active(Some(id));
        self.tabs.insert(id, tab);
        self.placed(id, section);
        tracing::debug!(%id, "tab attached");
        id
    }

    /// Forgets every closed tab that closed before `cutoff`. Returns how many.
    pub fn forget_closed_before(&mut self, cutoff: SystemTime) -> usize {
        let before = self.closed_tab_count();
        for batch in &mut self.closed {
            batch.retain(|c| c.at >= cutoff);
        }
        self.closed.retain(|batch| !batch.is_empty());
        before - self.closed_tab_count()
    }

    /// Number of closed tabs in the Closed list. A bulk close counts each tab.
    #[must_use]
    pub fn closed_tab_count(&self) -> usize {
        self.closed.iter().map(Vec::len).sum()
    }

    /// Number of closes that can be undone. A bulk close counts once.
    #[must_use]
    pub fn closed_count(&self) -> usize {
        self.closed.len()
    }

    /// How long ago the most recent close that can be undone happened.
    #[must_use]
    pub fn last_closed_ago(&self) -> Option<std::time::Duration> {
        let at = self.closed.last()?.iter().map(|c| c.at).max()?;
        SystemTime::now().duration_since(at).ok()
    }

    /// Reopens the most recent close where its tabs were, and shows the first tab
    /// it closed. Returns that tab.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        let batch = self.closed.pop()?;
        let mut shown = None;
        // Put tabs back in reverse order, so every saved index is valid again.
        for closed in batch.into_iter().rev() {
            shown = Some(self.put_back(closed));
        }
        let (index, id) = shown?;
        self.spaces[index].set_active(Some(id));
        self.active_space = index;
        Some(id)
    }

    /// Puts one closed tab back where it was, in its space, section and folder.
    /// Returns the space index and the tab. Does not show it.
    pub(super) fn put_back(&mut self, closed: ClosedTab) -> (usize, TabId) {
        let index = self.space_index(closed.space).unwrap_or(self.active_space);
        let id = closed.tab.id;
        let full = self.grid_full(self.spaces[index].profile);
        let section = match closed.section {
            Section::Essentials if full => Section::Tabs,
            s => s,
        };
        let list = self.list_mut(index, section);
        let at = closed.index.min(list.len());
        list.insert(at, id);
        let mut tab = closed.tab;
        if let Some(agent) = tab.agent.as_mut().filter(|a| !a.done) {
            // The agent's session no longer knows this tab, so it comes back done:
            // the human's, with its trail and replay. See ADR 0040.
            agent.done = true;
            agent.control = tandem_core::Control::Human;
        }
        self.tabs.insert(id, tab);
        self.placed(id, section);
        if let Some((folder, name)) = closed.folder.filter(|_| section.holds_folders()) {
            let space = &mut self.spaces[index];
            match space.folder_mut(folder) {
                Some(f) if f.section == section => f.tabs.push(id),
                Some(_) => {}
                None => space
                    .folders
                    .push(Folder::new(folder, name, section, vec![id])),
            }
            space.tidy_folders();
        }
        (index, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser_with(n: usize) -> (Browser, Vec<TabId>) {
        let mut b = Browser::default();
        let ids = (0..n)
            .map(|i| b.open_tab(format!("https://site{i}.test/"), format!("Site {i}")))
            .collect();
        (b, ids)
    }

    #[test]
    fn clear_closes_only_unpinned_human_tabs_and_reopens_as_one() {
        let (mut b, ids) = browser_with(3);
        b.set_pinned(ids[0], true).unwrap();
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        let clear = b.clearable_tabs();
        assert_eq!(clear, vec![ids[1], ids[2]]);
        assert_eq!(b.close_many(&clear), clear);
        assert_eq!(b.active_space().pinned(), &[ids[0]]);
        assert!(b.active_space().tabs().is_empty());
        assert_eq!(b.active_space().section(Section::Agents), &[agent]);
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[0]));
        assert_eq!(b.closed_count(), 1);

        assert_eq!(b.reopen_closed(), Some(ids[1]));
        assert_eq!(b.active_space().tabs(), &[ids[1], ids[2]]);
        assert_eq!(b.closed_count(), 0);
    }

    #[test]
    fn old_closed_tabs_are_forgotten() {
        let (mut b, ids) = browser_with(3);
        b.close_many(&[ids[0], ids[1]]);
        b.close_tab(ids[2]).unwrap();
        assert_eq!((b.closed_count(), b.closed_tab_count()), (2, 3));
        let start = SystemTime::now();
        assert_eq!(
            b.forget_closed_before(start - std::time::Duration::from_secs(60)),
            0
        );
        // Make the first batch an hour old.
        for c in &mut b.closed[0] {
            c.at = start - std::time::Duration::from_secs(3600);
        }
        assert_eq!(
            b.forget_closed_before(start - std::time::Duration::from_secs(60)),
            2
        );
        assert_eq!((b.closed_count(), b.closed_tab_count()), (1, 1));
        assert_eq!(b.reopen_closed(), Some(ids[2]));
    }

    #[test]
    fn close_below_and_others_skip_pinned_and_agent_tabs() {
        let (mut b, ids) = browser_with(4);
        b.set_pinned(ids[0], true).unwrap();
        b.open_agent_tab("claude", "https://a.test/", "");
        assert_eq!(b.tabs_below(ids[1]), vec![ids[2], ids[3]]);
        assert_eq!(b.tabs_below(ids[0]), vec![ids[1], ids[2], ids[3]]);
        assert!(b.tabs_below(ids[3]).is_empty());
        assert_eq!(b.other_tabs(ids[2]), vec![ids[1], ids[3]]);
        assert_eq!(b.other_tabs(ids[0]), vec![ids[1], ids[2], ids[3]]);
        assert!(b.tabs_below(TabId::new()).is_empty());
    }

    #[test]
    fn closing_a_pinned_tab_unloads_it_in_place() {
        let (mut b, ids) = browser_with(2);
        b.set_pinned(ids[0], true).unwrap();
        b.activate(ids[0]).unwrap();
        b.set_url(ids[0], "https://elsewhere.test/").unwrap();
        assert_eq!(b.close_tab(ids[0]), Ok(CloseOutcome::Unloaded));
        assert_eq!(b.active_space().pinned(), &[ids[0]]);
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[1]));
        let t = b.tab(ids[0]).unwrap();
        assert_eq!(t.url, "https://site0.test/");
        assert!(!t.left_pinned_page());
        assert_eq!(b.closed_count(), 0);

        assert_eq!(b.close_tab(ids[1]), Ok(CloseOutcome::Removed));
        assert_eq!(b.closed_count(), 1);
    }

    #[test]
    fn reopened_pinned_tab_keeps_its_pinned_page() {
        let (mut b, ids) = browser_with(1);
        b.set_pinned(ids[0], true).unwrap();
        b.set_url(ids[0], "https://elsewhere.test/").unwrap();
        b.close(ids[0]).unwrap();
        b.reopen_closed();
        let t = b.tab(ids[0]).unwrap();
        assert_eq!(t.pinned_url.as_deref(), Some("https://site0.test/"));
        assert!(t.left_pinned_page());
    }

    #[test]
    fn your_closed_tab_hands_over_to_your_tabs_not_an_agents() {
        let (mut b, ids) = browser_with(2);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.activate(ids[1]).unwrap();
        b.close(ids[1]).unwrap();
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[0]));
        b.close(ids[0]).unwrap();
        assert_eq!(
            b.active_tab().map(|t| t.id),
            Some(agent),
            "nothing else left"
        );
    }
}
