//! Most recently used order, for Ctrl+Tab.
//!
//! Each space keeps its tabs most recently shown first. Ctrl+Tab starts a cycle
//! over a snapshot of that order: each press while Control stays down steps one
//! tab further back, Ctrl+Shift+Tab steps forward again. Nothing is reordered
//! until Control comes up, so a quick Ctrl+Tab flips between the last two tabs
//! and holding it walks back through the rest.
//!
//! Essentials join the order of whichever space shows them, so each space keeps
//! its own memory of when it last used a tile.

use tandem_core::TabId;

use super::{Browser, SpaceId};

/// A Ctrl+Tab cycle in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Cycle {
    space: SpaceId,
    order: Vec<TabId>,
    at: usize,
}

impl Browser {
    /// Steps through the active space's tabs in most recently used order and shows
    /// the next one: further back when `back`, forward again otherwise. Starts a
    /// cycle if none is running. Returns the tab now shown.
    pub fn cycle_recent(&mut self, back: bool) -> Option<TabId> {
        let space_id = self.active_space().id();
        let active = self.active_space().active;
        let live = self.cycle.as_ref().is_some_and(|c| {
            c.space == space_id
                && c.order.get(c.at).copied() == active
                && c.order.iter().all(|t| self.tabs.contains_key(t))
        });
        if !live {
            self.cycle = Some(Cycle {
                space: space_id,
                order: self.recent_order(),
                at: 0,
            });
        }
        let cycle = self.cycle.as_mut()?;
        let n = cycle.order.len();
        if n == 0 {
            self.cycle = None;
            return None;
        }
        cycle.at = if back {
            (cycle.at + 1) % n
        } else {
            (cycle.at + n - 1) % n
        };
        let tab = cycle.order[cycle.at];
        // Show it without counting it as used. That happens when the cycle ends.
        self.spaces[self.active_space].active = Some(tab);
        Some(tab)
    }

    /// Ends a Ctrl+Tab cycle, as when Control comes up. The tab it landed on
    /// becomes the most recently used. Returns false when no cycle was running.
    pub fn end_cycle(&mut self) -> bool {
        let Some(cycle) = self.cycle.take() else {
            return false;
        };
        let Some(index) = self.spaces.iter().position(|s| s.id == cycle.space) else {
            return true;
        };
        let space = &mut self.spaces[index];
        if let Some(tab) = cycle.order.get(cycle.at).copied()
            && space.active == Some(tab)
        {
            space.set_active(Some(tab));
        }
        true
    }

    /// True while a Ctrl+Tab cycle runs.
    #[must_use]
    pub fn is_cycling(&self) -> bool {
        self.cycle.is_some()
    }

    /// The active space's tabs for a cycle: the shown tab, then the rest most
    /// recently used first, then tabs never shown, in sidebar order. Essentials
    /// count as the space's own: each space remembers when it last showed one.
    fn recent_order(&self) -> Vec<TabId> {
        let index = self.active_space;
        let space = self.active_space();
        let mut order: Vec<TabId> = space.active.into_iter().collect();
        for tab in space.recent.iter().copied().chain(self.sidebar_order()) {
            if !order.contains(&tab) && self.shows_in(index, tab) {
                order.push(tab);
            }
        }
        order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tabs a, b, c, d opened in order, then shown: a, c. Recent order: c, a, d, b.
    fn sample() -> (Browser, Vec<TabId>) {
        let mut b = Browser::default();
        let ids: Vec<TabId> = (0..4)
            .map(|i| b.open_tab(format!("https://t{i}.test/"), ""))
            .collect();
        b.activate(ids[0]).unwrap();
        b.activate(ids[2]).unwrap();
        (b, ids)
    }

    #[test]
    fn tapping_ctrl_tab_flips_between_the_last_two() {
        let (mut b, ids) = sample();
        assert_eq!(b.cycle_recent(true), Some(ids[0]));
        assert!(b.end_cycle());
        assert_eq!(b.cycle_recent(true), Some(ids[2]));
        assert!(b.end_cycle());
        assert_eq!(b.active_space().recent()[..2], [ids[2], ids[0]]);
        assert!(!b.end_cycle());
    }

    #[test]
    fn holding_ctrl_walks_further_back_and_shift_steps_forward() {
        let (mut b, ids) = sample();
        assert_eq!(b.cycle_recent(true), Some(ids[0]));
        assert_eq!(b.cycle_recent(true), Some(ids[3]));
        assert_eq!(b.cycle_recent(true), Some(ids[1]));
        assert_eq!(b.cycle_recent(true), Some(ids[2]), "wraps");
        assert_eq!(b.cycle_recent(false), Some(ids[1]));
        assert!(b.is_cycling());
        // Nothing moved in the recent list while cycling.
        assert_eq!(b.active_space().recent()[0], ids[2]);
        b.end_cycle();
        assert_eq!(b.active_space().recent()[0], ids[1]);
        assert_eq!(b.active_tab().map(|t| t.id), Some(ids[1]));
    }

    #[test]
    fn clicking_a_tab_mid_cycle_starts_a_fresh_one() {
        let (mut b, ids) = sample();
        b.cycle_recent(true);
        b.activate(ids[1]).unwrap();
        assert_eq!(b.cycle_recent(true), Some(ids[2]));
    }

    #[test]
    fn closed_tabs_leave_the_order() {
        let (mut b, ids) = sample();
        b.close(ids[0]).unwrap();
        assert!(!b.active_space().recent().contains(&ids[0]));
        assert_eq!(b.cycle_recent(true), Some(ids[3]));
    }

    #[test]
    fn empty_space_has_nothing_to_cycle() {
        let mut b = Browser::default();
        assert_eq!(b.cycle_recent(true), None);
        assert!(!b.is_cycling());
    }

    #[test]
    fn cycle_stays_in_the_active_space() {
        let (mut b, ids) = sample();
        let work = b.add_space("Work");
        let w = b
            .add_tab(
                work,
                super::super::Section::Tabs,
                "https://w.test/",
                "",
                true,
            )
            .unwrap();
        b.cycle_recent(true);
        b.end_cycle();
        assert_ne!(b.active_tab().map(|t| t.id), Some(w));
        assert!(ids.contains(&b.active_tab().map(|t| t.id).unwrap()));
    }
}
