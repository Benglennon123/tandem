//! Where the sidebar lists the two tabs of a split: together, as one group.
//!
//! A split changes no list. Each tab keeps its own place, and gets it back when
//! the split ends. Until then one of the two hosts the group, and the other's
//! row shows beside it there, the left pane's first.
//!
//! The host is the tab whose place shows most: never in a folded folder if the
//! other is not, yours before an agent's, loose before in a folder, then the
//! one listed first. So a pinned tab hosts one from your list. An Essential keeps its tile
//! and never hosts, but shows a row in its mate's group. Two Essentials have no
//! row to group.

use tandem_core::TabId;

use super::browser::Section;
use super::space::Space;
use super::split::SplitPair;

/// How well a place hosts a group. The least hosts.
type Rank = (bool, bool, bool, Section, usize);

impl Space {
    /// The tabs whose rows show at `tab`'s place: `tab` alone, both tabs of the
    /// split it hosts, or none while its mate hosts it.
    #[must_use]
    pub fn rows_at(&self, tab: TabId) -> [Option<TabId>; 2] {
        match self.split_of(tab) {
            Some(pair) => match self.split_host(pair) {
                Some(host) if host == tab => pair.tabs().map(Some),
                Some(_) => [None, None],
                None => [Some(tab), None],
            },
            None => [Some(tab), None],
        }
    }

    /// The tab whose place the group of `pair` shows at. `None` for two Essentials.
    fn split_host(&self, pair: SplitPair) -> Option<TabId> {
        pair.tabs()
            .into_iter()
            .filter_map(|t| Some((self.host_rank(t)?, t)))
            .min_by_key(|(rank, _)| *rank)
            .map(|(_, t)| t)
    }

    /// `None` for an Essential, which has no place in the lists.
    fn host_rank(&self, tab: TabId) -> Option<Rank> {
        let (section, index) = self.position(tab)?;
        let folder = self.folder_of(tab).and_then(|f| self.folder(f));
        let folded = folder.is_some_and(|f| f.is_collapsed());
        let agents = section.holds_agents();
        Some((folded, agents, folder.is_some(), section, index))
    }

    /// The section `tab`'s row shows in: its own, or its host's.
    #[must_use]
    pub fn listed_in(&self, tab: TabId) -> Option<Section> {
        let host = self.split_of(tab).and_then(|p| self.split_host(p));
        self.position(host.unwrap_or(tab)).map(|(s, _)| s)
    }

    /// True for a tab "Clear" and its like may close: a loose tab of yours, not
    /// grouped with a pinned one.
    #[must_use]
    pub fn is_clearable(&self, tab: TabId) -> bool {
        self.position(tab).is_some_and(|(s, _)| s.clearable())
            && self.folder_of(tab).is_none()
            && self.listed_in(tab).is_some_and(Section::clearable)
    }

    /// True when both `tab` and the active tab are on the page now: `tab` is the
    /// active one, or its split mate.
    #[must_use]
    pub fn is_on_page(&self, tab: TabId) -> bool {
        self.active.is_some_and(|active| {
            active == tab || self.split_of(active).is_some_and(|p| p.contains(tab))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;

    fn browser(n: usize) -> (Browser, Vec<TabId>) {
        let mut b = Browser::new("Home");
        let ids = (0..n)
            .map(|i| b.open_tab(format!("https://t{i}.test/"), ""))
            .collect();
        (b, ids)
    }

    fn order(b: &Browser) -> Vec<TabId> {
        b.active_space().ordered().collect()
    }

    #[test]
    fn a_split_lists_its_tabs_together_and_gives_their_places_back() {
        let (mut b, t) = browser(4);
        b.split(t[3], t[1]).unwrap();
        assert_eq!(order(&b), [t[0], t[3], t[1], t[2]], "left pane first");
        b.swap_split(t[1]).unwrap();
        assert_eq!(order(&b), [t[0], t[1], t[3], t[2]]);
        assert_eq!(b.sidebar_order(), order(&b), "the number keys follow");
        b.unsplit(t[1]);
        assert_eq!(order(&b), t);
    }

    #[test]
    fn a_pinned_tab_hosts_yours_and_yours_hosts_an_agents() {
        let (mut b, t) = browser(3);
        b.set_pinned(t[0], true).unwrap();
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.split(t[2], t[0]).unwrap();
        b.split(agent, t[1]).unwrap();
        assert_eq!(order(&b), [t[2], t[0], agent, t[1]]);
        let space = b.active_space();
        assert_eq!(space.listed_in(t[2]), Some(Section::Pinned));
        assert_eq!(space.listed_in(agent), Some(Section::Tabs));
        // Beside a pinned tab, "Clear" leaves yours alone.
        assert_eq!(b.clearable_tabs(), [t[1]]);
        assert!(b.tab(t[2]).unwrap().pinned_url.is_none(), "not pinned");
    }

    #[test]
    fn a_tab_in_an_open_folder_still_hosts_an_agents() {
        let (mut b, t) = browser(2);
        b.new_folder(&t[..1], Section::Pinned, None).unwrap();
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.split(t[0], agent).unwrap();
        assert_eq!(b.active_space().listed_in(agent), Some(Section::Pinned));
    }

    #[test]
    fn a_folded_folder_never_takes_the_group_out_of_sight() {
        let (mut b, t) = browser(4);
        let one = b.new_folder(&t[..1], Section::Tabs, None).unwrap().unwrap();
        b.new_folder(&t[1..2], Section::Tabs, None).unwrap();
        b.split(t[0], t[3]).unwrap();
        assert_eq!(b.active_space().rows_at(t[0]), [None, None], "loose hosts");
        b.split(t[0], t[1]).unwrap();
        assert_eq!(b.active_space().rows_at(t[1]), [None, None]);
        b.toggle_folder(one);
        assert_eq!(b.active_space().rows_at(t[0]), [None, None], "open hosts");
    }

    #[test]
    fn an_essential_shows_a_row_beside_its_mate() {
        let (mut b, t) = browser(3);
        b.add_essential(t[0], 0).unwrap();
        b.split(t[0], t[2]).unwrap();
        let space = b.active_space();
        assert_eq!(space.rows_at(t[2]), [Some(t[0]), Some(t[2])]);
        assert_eq!(b.sidebar_order(), t, "it counts once, as its tile");
        b.add_essential(t[1], 1).unwrap();
        b.split(t[0], t[1]).unwrap();
        assert_eq!(b.active_space().rows_at(t[2]), [Some(t[2]), None]);
    }

    #[test]
    fn both_panes_are_on_the_page_only_while_the_split_shows() {
        let (mut b, t) = browser(3);
        b.split(t[0], t[1]).unwrap();
        b.activate(t[0]).unwrap();
        assert!(b.active_space().is_on_page(t[0]) && b.active_space().is_on_page(t[1]));
        assert!(!b.active_space().is_on_page(t[2]));
        b.activate(t[2]).unwrap();
        assert!(!b.active_space().is_on_page(t[1]));
    }
}
