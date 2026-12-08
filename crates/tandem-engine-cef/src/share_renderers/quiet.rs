//! Which hidden pages to freeze, so a busy one adds no input lag to the page in
//! front that shares its renderer.
//!
//! Pages that share a renderer process share its main thread. A hidden page that
//! runs long tasks there delays every key and click of the shown page by up to a
//! task's length. Chromium throttles a hidden page's timers but not its other
//! tasks, such as messages and network events. So while a page is shown, the
//! hidden human pages in its process are frozen: they run nothing until they are
//! shown, or no shown page shares their process any more. Chromium lets a page run
//! again by itself when it is shown.
//!
//! Never frozen: a page an agent holds, a page loading ahead for the human, and a
//! page that held unsent input when it left the screen. CEF patch 0011's
//! `Tandem.freeze` refuses a page that plays or captures media, holds a device or
//! a web lock, or has a WebRTC connection, as Chrome's freezing policy does.
//!
//! Plain data, no CEF, so it is tested in every build. `embed::quiet_neighbours`
//! feeds it and sends what it plans.

use std::collections::{BTreeSet, HashMap};

/// What [`Neighbours`] knows of one browser.
#[derive(Debug, Clone, Copy, Default)]
struct Page {
    /// On screen now.
    shown: bool,
    /// An agent holds it.
    held: bool,
}

/// The pages to freeze and to let run again, by browser ID.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    /// Pages to freeze now.
    pub(crate) freeze: Vec<i32>,
    /// Pages frozen before that may run again.
    pub(crate) thaw: Vec<i32>,
}

/// Every browser's state, and the pages frozen now.
#[derive(Debug, Default)]
pub(crate) struct Neighbours {
    pages: HashMap<i32, Page>,
    frozen: BTreeSet<i32>,
}

impl Neighbours {
    /// The browser's page came on screen, or left it.
    pub(crate) fn shown(&mut self, id: i32, shown: bool) {
        self.pages.entry(id).or_default().shown = shown;
        if shown {
            // Chromium lets a shown page run again by itself.
            self.frozen.remove(&id);
        }
    }

    /// An agent took the browser, or gave it back.
    pub(crate) fn held(&mut self, id: i32, held: bool) {
        self.pages.entry(id).or_default().held = held;
    }

    /// The browser closed.
    pub(crate) fn closed(&mut self, id: i32) {
        self.pages.remove(&id);
        self.frozen.remove(&id);
    }

    /// Works out which pages to freeze and which to let run again, and takes the
    /// result as done. `browsers` lists every live browser, `process` gives the
    /// renderer process of a browser's page once known, and `exempt` names pages
    /// that must keep running, such as one loading ahead or holding input.
    pub(crate) fn plan(
        &mut self,
        browsers: &[i32],
        process: impl Fn(i32) -> Option<i32>,
        exempt: impl Fn(i32) -> bool,
    ) -> Plan {
        let page = |id: i32| self.pages.get(&id).copied().unwrap_or_default();
        let in_front: BTreeSet<i32> = browsers
            .iter()
            .filter(|&&id| page(id).shown)
            .filter_map(|&id| process(id))
            .collect();
        let wanted: BTreeSet<i32> = browsers
            .iter()
            .copied()
            .filter(|&id| {
                let p = page(id);
                !p.shown
                    && !p.held
                    && process(id).is_some_and(|pid| in_front.contains(&pid))
                    && !exempt(id)
            })
            .collect();
        let plan = Plan {
            freeze: wanted.difference(&self.frozen).copied().collect(),
            thaw: self
                .frozen
                .difference(&wanted)
                .copied()
                .filter(|id| browsers.contains(id) && !page(*id).shown)
                .collect(),
        };
        self.frozen = wanted;
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Browsers 1 to 4: 1 shown in process 10, 2 and 3 hidden in 10, 4 hidden in 20.
    fn setup() -> (Neighbours, Vec<i32>, HashMap<i32, i32>) {
        let mut n = Neighbours::default();
        n.shown(1, true);
        for id in [2, 3, 4] {
            n.shown(id, false);
        }
        let pids = HashMap::from([(1, 10), (2, 10), (3, 10), (4, 20)]);
        (n, vec![1, 2, 3, 4], pids)
    }

    #[test]
    fn freezes_hidden_pages_sharing_the_shown_pages_process_once() {
        let (mut n, all, pids) = setup();
        let plan = n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        assert_eq!(plan.freeze, vec![2, 3]);
        assert!(plan.thaw.is_empty());
        let again = n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        assert_eq!(again, Plan::default());
    }

    #[test]
    fn a_page_of_another_process_or_with_none_yet_runs() {
        let (mut n, mut all, mut pids) = setup();
        all.push(5);
        n.shown(5, false);
        let plan = n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        assert!(!plan.freeze.contains(&4));
        assert!(!plan.freeze.contains(&5));
        pids.insert(5, 10);
        let plan = n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        assert_eq!(plan.freeze, vec![5]);
    }

    #[test]
    fn switching_to_another_process_lets_the_neighbours_run() {
        let (mut n, all, pids) = setup();
        n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        n.shown(1, false);
        n.shown(4, true);
        let plan = n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        assert_eq!(plan.thaw, vec![2, 3]);
        assert!(plan.freeze.is_empty());
    }

    #[test]
    fn switching_within_the_process_freezes_the_page_left() {
        let (mut n, all, pids) = setup();
        n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        n.shown(1, false);
        n.shown(2, true);
        let plan = n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        assert_eq!(plan.freeze, vec![1]);
        // 2 was shown, so Chromium let it run already. 3 stays frozen.
        assert!(plan.thaw.is_empty());
    }

    #[test]
    fn agents_pages_and_exempt_pages_run() {
        let (mut n, all, pids) = setup();
        n.held(2, true);
        let plan = n.plan(&all, |id| pids.get(&id).copied(), |id| id == 3);
        assert!(plan.freeze.is_empty());
    }

    #[test]
    fn a_frozen_page_an_agent_takes_runs_again() {
        let (mut n, all, pids) = setup();
        n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        n.held(3, true);
        let plan = n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        assert_eq!(plan.thaw, vec![3]);
    }

    #[test]
    fn a_closed_page_is_forgotten() {
        let (mut n, all, pids) = setup();
        n.plan(&all, |id| pids.get(&id).copied(), |_| false);
        n.closed(2);
        let rest: Vec<i32> = all.into_iter().filter(|&id| id != 2).collect();
        let plan = n.plan(&rest, |id| pids.get(&id).copied(), |_| false);
        assert!(plan.thaw.is_empty());
        assert!(plan.freeze.is_empty());
    }
}
