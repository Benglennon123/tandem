//! Scrolling your tabs along the tab row. Essentials, pinned tabs, the "+" and
//! the agent tabs hold still, and an upright hairline marks each end where
//! more tabs wait. The offset is `model::sidebar_scroll`, as in the sidebar.

use super::super::Rect;
use super::super::page::SpaceLayout;
use crate::model::layout::SidebarItem;
use crate::tokens::{HAIRLINE, space};

impl SpaceLayout {
    /// Where the tab row's list shows, from its left edge to its right, in page
    /// coordinates. `None` in the sidebar.
    #[must_use]
    pub fn strip_view(&self) -> Option<(f64, f64)> {
        self.cross.map(|c| c.list)
    }

    /// True when the agent tabs keep the row's right end rather than scroll.
    #[must_use]
    pub fn agents_hold_still(&self) -> bool {
        self.cross.is_some_and(|c| c.agents_hold)
    }

    /// The farthest the tab row's list scrolls. Zero in the sidebar.
    #[must_use]
    pub fn strip_max_scroll(&self) -> f64 {
        self.cross.map_or(0.0, |c| (c.end - c.list.1).max(0.0))
    }

    /// The hairlines at the list's left and right end, each only while more
    /// tabs wait past it.
    #[must_use]
    pub fn strip_edges(&self) -> [Option<Rect>; 2] {
        let Some(c) = self.cross else {
            return [None, None];
        };
        let line = |x: f64| {
            Rect::new(
                x,
                c.top + space::S4,
                HAIRLINE,
                (c.height - 2.0 * space::S4).max(0.0),
            )
        };
        [
            (self.scroll > 0.0).then(|| line(c.list.0)),
            (self.scroll < self.strip_max_scroll()).then(|| line(c.list.1 - HAIRLINE)),
        ]
    }

    /// The row's items as they read from left to right, for the keyboard. The
    /// items themselves keep those that hold still first.
    #[must_use]
    pub fn reading_order(&self) -> Vec<(SidebarItem, Rect)> {
        let (still, list) = self.items.split_at(self.fixed);
        let Some(c) = self.cross else {
            return self.items.clone();
        };
        let (before, after): (Vec<_>, Vec<_>) = still
            .iter()
            .partition(|(i, r)| *i != SidebarItem::NewTab && r.x < c.list.0);
        [before, list.to_vec(), after].concat()
    }
}

#[cfg(test)]
mod tests {
    use tandem_core::TabId;

    use super::super::{STRIP_ICON, STRIP_TAB_MIN, layout_strip};
    use super::*;
    use crate::model::Browser;
    use crate::model::browser::Section;
    use crate::model::layout::SidebarHit;

    fn crowded(pinned: usize, tabs: usize, agents: usize) -> (Browser, Vec<TabId>, Vec<TabId>) {
        let mut b = Browser::default();
        let ids: Vec<TabId> = (0..pinned + tabs)
            .map(|i| b.open_tab(format!("https://t{i}.test/"), ""))
            .collect();
        for id in &ids[..pinned] {
            b.set_pinned(*id, true).unwrap();
        }
        let agents = (0..agents)
            .map(|i| b.open_agent_tab("claude", format!("https://a{i}.test/"), ""))
            .collect();
        (b, ids, agents)
    }

    fn strip(b: &Browser, width: f64) -> SpaceLayout {
        layout_strip(b.active_space(), b.essentials(), width, 20.0, None)
    }

    fn rect(l: &SpaceLayout, id: TabId) -> Rect {
        l.rect_of(SidebarItem::Tab(id)).unwrap()
    }

    #[test]
    fn a_row_with_room_does_not_scroll() {
        let (b, ..) = crowded(1, 3, 1);
        let l = strip(&b, 1000.0);
        assert_eq!(l.strip_max_scroll(), 0.0);
        assert_eq!(l.strip_edges(), [None, None]);
    }

    #[test]
    fn a_crowded_row_scrolls_your_tabs_and_holds_the_rest() {
        let (b, ids, agents) = crowded(2, 30, 2);
        let plain = strip(&b, 1000.0);
        let max = plain.strip_max_scroll();
        assert!(max > 0.0);
        let end = plain.clone().scrolled(max);
        // The last tab shows whole at the end, just before the "+".
        let (from, to) = end.strip_view().unwrap();
        let last = rect(&end, ids[31]);
        assert!(last.x >= from && (last.max_x() - to).abs() < 1e-9);
        for still in [
            SidebarItem::Tab(ids[0]),
            SidebarItem::NewTab,
            SidebarItem::Tab(agents[0]),
        ] {
            assert_eq!(plain.rect_of(still), end.rect_of(still));
        }
        assert_eq!(plain.agents, end.agents);
        assert!(end.agents.unwrap().max_x() <= 1000.0, "agents stay in view");
        assert!(plain.rect_of(SidebarItem::NewTab).unwrap().max_x() <= 1000.0);
    }

    #[test]
    fn an_edge_shows_only_where_more_tabs_wait() {
        let (b, ..) = crowded(0, 30, 0);
        let plain = strip(&b, 1000.0);
        let max = plain.strip_max_scroll();
        let shown = |l: SpaceLayout| l.strip_edges().map(|e| e.is_some());
        assert_eq!(shown(plain.clone()), [false, true]);
        assert_eq!(shown(plain.clone().scrolled(50.0)), [true, true]);
        assert_eq!(shown(plain.scrolled(max)), [true, false]);
    }

    #[test]
    fn tabs_scrolled_out_take_no_clicks_or_drops() {
        let (b, ids, _) = crowded(2, 30, 0);
        let l = strip(&b, 1000.0).scrolled(200.0);
        let pin = rect(&l, ids[1]);
        // A tab of yours lies under the pinned icon now. The icon answers.
        assert_eq!(
            l.hit(pin.center().0, pin.center().1),
            Some(SidebarHit::Item(SidebarItem::Tab(ids[1])))
        );
        let (from, to) = l.strip_view().unwrap();
        for x in [from + 1.0, (from + to) / 2.0, to - 1.0] {
            let d = l.drop_target(x, 20.0, false, None).unwrap();
            // The place after the last pinned tab is just outside the list.
            let shown = d.line.x >= from - 8.0 && d.line.max_x() <= to + 8.0;
            assert!(shown || d.section == Section::Pinned, "{x}");
        }
    }

    #[test]
    fn a_narrow_window_makes_agents_icons_then_scrolls_pinned() {
        let (b, _, agents) = crowded(2, 10, 4);
        let l = strip(&b, 560.0);
        assert!((rect(&l, agents[0]).width - STRIP_ICON).abs() < 1e-9);
        assert!(l.strip_view().unwrap().1 - l.strip_view().unwrap().0 >= 2.0 * STRIP_TAB_MIN);

        let (b, ids, _) = crowded(12, 10, 0);
        let l = strip(&b, 560.0);
        assert!(
            !l.holds_still(SidebarItem::Tab(ids[0])),
            "pinned tabs scroll"
        );
        assert!(l.rect_of(SidebarItem::NewTab).unwrap().max_x() <= 560.0);
    }

    #[test]
    fn every_agent_tab_stays_in_reach() {
        let (b, _, agents) = crowded(2, 10, 30);
        let l = strip(&b, 560.0);
        let end = l.clone().scrolled(l.strip_max_scroll());
        let (from, to) = end.strip_view().unwrap();
        let last = rect(&end, *agents.last().unwrap());
        assert!(last.x >= from && last.max_x() <= to + 1e-9);
        assert_ne!(l.agents, end.agents, "their hairline scrolls with them");
    }

    #[test]
    fn the_keyboard_walks_the_row_from_left_to_right() {
        let (b, ids, agents) = crowded(1, 30, 1);
        let l = strip(&b, 1000.0);
        let order: Vec<SidebarItem> = l.reading_order().into_iter().map(|(i, _)| i).collect();
        assert_eq!(order.first(), Some(&SidebarItem::Tab(ids[0])));
        assert_eq!(order[1], SidebarItem::Tab(ids[1]));
        assert_eq!(order[order.len() - 2], SidebarItem::NewTab);
        assert_eq!(order.last(), Some(&SidebarItem::Tab(agents[0])));
        assert_eq!(b.active_space().section(Section::Tabs).len(), 30);
    }
}
