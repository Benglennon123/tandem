//! The recently closed list: every tab on the closed stack, newest first, with
//! who closed it, and reopening any one of them.
//!
//! One list holds every close: yours, auto-archive's and an agent's. Archived
//! tabs are not a second list, they are entries marked "archived". "Reopen closed
//! tab" still takes the newest batch whole. Picking an entry here takes only that
//! tab out of its batch and puts it back in its own space, section and folder.
//! Removing an entry forgets that one tab for good and leaves its batch mates.

use std::time::SystemTime;

use tandem_core::TabId;

use super::{Browser, SpaceId};

/// Who closed a tab.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ClosedBy {
    /// The human closed it.
    #[default]
    You,
    /// Auto-archive closed it after it went unused.
    Archive,
    /// An agent closed a tab it opened. Holds the agent's name.
    Agent(String),
}

/// One closed tab, as the recently closed list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedEntry {
    /// The tab's ID. Reopening keeps it.
    pub tab: TabId,
    /// Title to show, or the host while the page had none.
    pub title: String,
    /// The URL it was on.
    pub url: String,
    /// Host of that URL.
    pub host: String,
    /// The space it closed in.
    pub space: SpaceId,
    /// That space's name, or `None` if the space is gone. It then reopens in the
    /// space showing.
    pub space_name: Option<String>,
    /// True when it closed in the space showing now.
    pub here: bool,
    /// Who closed it.
    pub by: ClosedBy,
    /// When it closed, by the wall clock.
    pub closed_at: SystemTime,
}

impl ClosedEntry {
    /// The second line: who closed it, where and the site. An agent's close is
    /// worded like its status line, "claude · closed".
    #[must_use]
    pub fn subtitle(&self) -> String {
        let mut parts = Vec::with_capacity(4);
        match &self.by {
            ClosedBy::You => {}
            ClosedBy::Archive => parts.push("archived".to_owned()),
            ClosedBy::Agent(name) => parts.push(format!("{name} · closed")),
        }
        parts.push(self.host.clone());
        if let Some(name) = self.space_name.as_ref().filter(|_| !self.here) {
            parts.push(format!("in {name}"));
        }
        parts.join(" · ")
    }

    /// True when an agent closed it, so the row is marked as the agent's.
    #[must_use]
    pub fn by_agent(&self) -> bool {
        matches!(self.by, ClosedBy::Agent(_))
    }
}

impl Browser {
    /// Every closed tab, the space showing first, then the other spaces. Newest
    /// first within each.
    #[must_use]
    pub fn closed_entries(&self) -> Vec<ClosedEntry> {
        let active = self.active_space().id;
        let mut all: Vec<ClosedEntry> = self
            .closed
            .iter()
            .rev()
            .flat_map(|batch| batch.iter().rev())
            .map(|c| ClosedEntry {
                tab: c.tab.id,
                title: c.tab.display_title(),
                url: c.tab.url.clone(),
                host: c.tab.host(),
                space: c.space,
                space_name: self.space(c.space).map(|s| s.name.clone()),
                here: c.space == active,
                by: c.by.clone(),
                closed_at: c.at,
            })
            .collect();
        // Stable, so newest first holds inside each group.
        all.sort_by_key(|e| !e.here);
        all
    }

    /// Reopens one closed tab where it was, switches to its space and shows it.
    /// The rest of its batch stays closed. Returns `None` if it is not closed.
    pub fn reopen_one(&mut self, tab: TabId) -> Option<TabId> {
        let (b, i) =
            self.closed.iter().enumerate().find_map(|(b, batch)| {
                batch.iter().position(|c| c.tab.id == tab).map(|i| (b, i))
            })?;
        let closed = self.closed[b].remove(i);
        if self.closed[b].is_empty() {
            self.closed.remove(b);
        }
        let (index, id) = self.put_back(closed);
        self.spaces[index].set_active(Some(id));
        self.active_space = index;
        tracing::debug!(%tab, "closed tab reopened from the list");
        Some(id)
    }

    /// Forgets one closed tab, so it leaves the list and no reopen brings it
    /// back. The rest of its batch stays closed. Returns false if it is not closed.
    pub fn forget_closed(&mut self, tab: TabId) -> bool {
        let Some(b) = self
            .closed
            .iter()
            .position(|batch| batch.iter().any(|c| c.tab.id == tab))
        else {
            return false;
        };
        self.closed[b].retain(|c| c.tab.id != tab);
        if self.closed[b].is_empty() {
            self.closed.remove(b);
        }
        tracing::debug!(%tab, "closed tab removed from the list");
        true
    }

    /// Marks closed tabs as closed by auto-archive.
    pub fn mark_archived(&mut self, tabs: &[TabId]) {
        self.mark_closed(tabs, |_| ClosedBy::Archive);
    }

    /// Marks a closed tab as closed by the agent that opened it. A tab no agent
    /// opened stays yours.
    pub fn mark_closed_by_agent(&mut self, tab: TabId) {
        self.mark_closed(&[tab], |c| {
            c.tab
                .agent
                .as_ref()
                .map_or(ClosedBy::You, |a| ClosedBy::Agent(a.name.clone()))
        });
    }

    /// Sets who closed each of `tabs` in the newest batch, the one just closed.
    fn mark_closed(&mut self, tabs: &[TabId], by: impl Fn(&super::closing::ClosedTab) -> ClosedBy) {
        let Some(batch) = self.closed.last_mut() else {
            return;
        };
        for closed in batch.iter_mut().filter(|c| tabs.contains(&c.tab.id)) {
            closed.by = by(closed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn browser_with(n: usize) -> (Browser, Vec<TabId>) {
        let mut b = Browser::new("Home");
        let ids = (0..n)
            .map(|i| b.open_tab(format!("https://www.site{i}.test/a"), format!("Site {i}")))
            .collect();
        (b, ids)
    }

    #[test]
    fn lists_closes_newest_first_with_yours_unmarked() {
        let (mut b, ids) = browser_with(3);
        b.close(ids[0]).unwrap();
        b.close(ids[2]).unwrap();
        let list = b.closed_entries();
        let tabs: Vec<_> = list.iter().map(|e| e.tab).collect();
        assert_eq!(tabs, vec![ids[2], ids[0]]);
        assert_eq!(list[0].title, "Site 2");
        assert_eq!(list[0].subtitle(), "site2.test");
        assert!(!list[0].by_agent());
    }

    #[test]
    fn a_batch_lists_each_tab_newest_first() {
        let (mut b, ids) = browser_with(3);
        b.close_many(&[ids[0], ids[1]]);
        let tabs: Vec<_> = b.closed_entries().iter().map(|e| e.tab).collect();
        assert_eq!(tabs, vec![ids[1], ids[0]]);
    }

    #[test]
    fn this_space_comes_first_and_others_are_named() {
        let (mut b, ids) = browser_with(1);
        b.close(ids[0]).unwrap();
        b.add_space("Work");
        assert!(b.switch_space(1));
        let there = b.open_tab("https://w.test/", "W");
        b.close(there).unwrap();
        let list = b.closed_entries();
        assert_eq!(list[0].tab, there);
        assert!(list[0].here);
        assert_eq!(list[1].tab, ids[0]);
        assert_eq!(list[1].subtitle(), "site0.test · in Home");
    }

    #[test]
    fn picking_one_reopens_it_in_its_space_and_leaves_its_batch() {
        let (mut b, ids) = browser_with(3);
        b.close_many(&[ids[0], ids[1]]);
        b.add_space("Work");
        assert!(b.switch_space(1));

        assert_eq!(b.reopen_one(ids[1]), Some(ids[1]));
        assert_eq!(b.active_space().name, "Home");
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[1]));
        assert_eq!(b.active_space().tabs(), &[ids[1], ids[2]]);

        // Its batch mate is still closed, and the next Cmd+Shift+T brings it back.
        assert_eq!(b.closed_count(), 1);
        assert_eq!(b.reopen_closed(), Some(ids[0]));
        assert_eq!(b.active_space().tabs(), &[ids[0], ids[1], ids[2]]);
        assert_eq!(b.closed_count(), 0);
        assert_eq!(b.reopen_one(ids[0]), None);
    }

    #[test]
    fn removing_one_forgets_only_that_tab() {
        let (mut b, ids) = browser_with(3);
        b.close_many(&[ids[0], ids[1]]);
        b.close(ids[2]).unwrap();

        assert!(b.forget_closed(ids[1]));
        assert!(!b.forget_closed(ids[1]), "already gone");
        let tabs: Vec<_> = b.closed_entries().iter().map(|e| e.tab).collect();
        assert_eq!(tabs, vec![ids[2], ids[0]]);

        // Its batch mate still comes back with the batch, without it.
        assert_eq!(b.reopen_closed(), Some(ids[2]));
        assert_eq!(b.reopen_closed(), Some(ids[0]));
        assert_eq!(b.closed_count(), 0);
        assert!(b.tab(ids[1]).is_none());

        // Removing a batch's last tab drops the batch, so undo skips it.
        b.close(ids[0]).unwrap();
        assert!(b.forget_closed(ids[0]));
        assert_eq!(b.closed_count(), 0);
        assert_eq!(b.reopen_closed(), None);
    }

    #[test]
    fn archived_tabs_are_marked_not_listed_twice() {
        let (mut b, ids) = browser_with(3);
        b.close_many(&[ids[0], ids[1]]);
        b.mark_archived(&[ids[0], ids[1]]);
        let list = b.closed_entries();
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|e| e.by == ClosedBy::Archive));
        assert_eq!(list[0].subtitle(), "archived · site1.test");
    }

    #[test]
    fn an_agents_close_is_marked_as_the_agents() {
        let (mut b, ids) = browser_with(1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "Agent page");
        b.close(agent).unwrap();
        b.mark_closed_by_agent(agent);
        let entry = &b.closed_entries()[0];
        assert!(entry.by_agent());
        assert_eq!(entry.subtitle(), "claude · closed · a.test");

        // Your own tab is never marked as an agent's.
        b.close(ids[0]).unwrap();
        b.mark_closed_by_agent(ids[0]);
        assert_eq!(b.closed_entries()[0].by, ClosedBy::You);
    }

    #[test]
    fn a_reopened_agent_tab_comes_back_done() {
        let (mut b, _) = browser_with(1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.close(agent).unwrap();
        b.reopen_one(agent);
        let a = b.tab(agent).and_then(|t| t.agent.as_ref()).unwrap();
        assert!(a.done);
        assert_eq!(a.control, tandem_core::Control::Human);
    }
}
