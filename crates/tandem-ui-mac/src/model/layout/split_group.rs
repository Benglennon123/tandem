//! Geometry of a split's group in the tab list: its two rows as one block, one
//! right over the other, or side by side in the strip.
//!
//! The block is the rows' own frames joined, so it scrolls and shifts with them. Which rows go together is
//! `model::split_group`.

use tandem_core::TabId;

use super::page::SpaceLayout;
use super::{AGENT_ROW_HEIGHT, ROW_GAP, ROW_HEIGHT, Rect, SidebarItem};
use crate::model::browser::Space;
use crate::model::split::SplitPair;

/// Places the rows that show at `tab`'s place, from `at` down in a list `width`
/// wide. Returns how far down the next row starts, zero when none show here.
pub(super) fn place_rows(
    page: &Space,
    tab: TabId,
    at: (f64, f64),
    width: f64,
    items: &mut Vec<(SidebarItem, Rect)>,
) -> f64 {
    let (x, top) = at;
    let height_of = |id| match page.position(id) {
        Some((section, _)) if section.holds_agents() => AGENT_ROW_HEIGHT,
        _ => ROW_HEIGHT,
    };
    match page.rows_at(tab) {
        [Some(left), Some(right)] => {
            let mut y = top;
            for id in [left, right] {
                let height = height_of(id);
                let row = Rect::new(x, y, width, height);
                items.push((SidebarItem::Tab(id), row));
                y += height;
            }
            y + ROW_GAP - top
        }
        [Some(id), None] | [None, Some(id)] => {
            let row = Rect::new(x, top, width, height_of(id));
            items.push((SidebarItem::Tab(id), row));
            row.height + ROW_GAP
        }
        [None, None] => 0.0,
    }
}

/// The splits of `page` with both rows in `items`.
pub(super) fn shown(page: &Space, items: &[(SidebarItem, Rect)]) -> Vec<SplitPair> {
    let listed = |t: TabId| items.iter().any(|(i, _)| *i == SidebarItem::Tab(t));
    page.splits()
        .iter()
        .copied()
        .filter(|p| p.tabs().into_iter().all(listed))
        .collect()
}

impl SpaceLayout {
    /// The block of the group holding `tab`'s row, if it is in one.
    #[must_use]
    pub fn split_block(&self, tab: TabId) -> Option<Rect> {
        let pair = self.splits.iter().find(|p| p.contains(tab))?;
        let [a, b] = pair.tabs().map(|t| self.rect_of(SidebarItem::Tab(t)));
        let (a, b) = (a?, b?);
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        let (right, foot) = (a.max_x().max(b.max_x()), a.max_y().max(b.max_y()));
        Some(Rect::new(x, y, right - x, foot - y))
    }

    /// True for a row among those that hold still above the list.
    #[must_use]
    pub fn holds_still(&self, item: SidebarItem) -> bool {
        self.items[..self.fixed].iter().any(|(i, _)| *i == item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;
    use crate::model::browser::Section;
    use crate::model::layout::{SIDEBAR_PAD, layout_space, layout_strip};

    const X: f64 = 120.0;

    fn browser(n: usize) -> (Browser, Vec<TabId>) {
        let mut b = Browser::default();
        let ids = (0..n)
            .map(|i| b.open_tab(format!("https://t{i}.test/"), ""))
            .collect();
        (b, ids)
    }

    fn lay_out(b: &Browser) -> SpaceLayout {
        layout_space(b.active_space(), b.essentials(), 240.0)
    }

    fn row(l: &SpaceLayout, tab: TabId) -> Rect {
        l.rect_of(SidebarItem::Tab(tab)).unwrap()
    }

    #[test]
    fn a_split_is_one_block_clear_of_the_rows_around_it() {
        let (mut b, t) = browser(4);
        b.split(t[3], t[1]).unwrap();
        let l = lay_out(&b);
        let block = l.split_block(t[1]).unwrap();
        assert_eq!(l.split_block(t[3]), Some(block));
        assert_eq!(l.split_block(t[0]), None);
        let (top, foot) = (row(&l, t[3]), row(&l, t[1]));
        assert_eq!(top.max_y(), foot.y, "no gap between the two");
        assert_eq!((top.y, foot.max_y()), (block.y, block.max_y()));
        // As wide as a lone row, and a row gap from its neighbours.
        let lone = row(&l, t[0]);
        assert_eq!((block.x, block.width), (lone.x, lone.width));
        assert_eq!(block.y, lone.max_y() + ROW_GAP);
        assert_eq!(row(&l, t[2]).y, block.max_y() + ROW_GAP);
        // It scrolls with its rows.
        let moved = l.scrolled(30.0);
        assert_eq!(moved.split_block(t[1]).unwrap().y, block.y - 30.0);
    }

    #[test]
    fn nothing_lands_inside_a_group() {
        let (mut b, t) = browser(4);
        b.split(t[1], t[3]).unwrap();
        let l = lay_out(&b);
        let block = l.split_block(t[1]).unwrap();
        let from = Some((Section::Tabs, 0));
        for y in [block.y + 10.0, block.center().1 - 1.0, block.max_y() - 10.0] {
            if let Some(d) = l.drop_target(X, y, false, from) {
                assert!(!block.contains(X, d.line.center().1), "{y}");
            }
        }
        let under = l.drop_target(X, block.max_y() + 1.0, false, from).unwrap();
        assert_eq!(under.index, 1, "between the host and the tab under it");
    }

    #[test]
    fn a_row_pulled_out_lands_even_where_it_came_from() {
        let (mut b, t) = browser(3);
        b.split(t[0], t[2]).unwrap();
        let l = lay_out(&b);
        let below = row(&l, t[1]).max_y() + 1.0;
        let home = Some((Section::Tabs, 2));
        assert_eq!(l.drop_target(X, below, false, home), None);
        let out = l.pull_out_target(X, below, false, home).unwrap();
        assert_eq!((out.section, out.index), (Section::Tabs, 2));
    }

    #[test]
    fn an_agents_row_joins_yours_at_its_own_height() {
        let (mut b, t) = browser(1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.split(t[0], agent).unwrap();
        let l = lay_out(&b);
        assert_eq!(row(&l, agent).height, AGENT_ROW_HEIGHT);
        assert!(
            l.agents.is_none(),
            "no agent tab is left under the hairline"
        );
    }

    #[test]
    fn an_agents_tab_hosts_an_essential() {
        let (mut b, t) = browser(2);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        b.add_essential(t[0], 0).unwrap();
        b.split(t[0], agent).unwrap();
        let l = lay_out(&b);
        let (block, zone) = (l.split_block(agent).unwrap(), l.agents.unwrap());
        assert!(block.y > zone.y && block.max_y() <= zone.max_y());
        assert!(l.rect_of(SidebarItem::Essential(t[0])).is_some());
    }

    #[test]
    fn a_group_with_a_pinned_tab_holds_still() {
        let (mut b, t) = browser(2);
        b.set_pinned(t[0], true).unwrap();
        b.split(t[0], t[1]).unwrap();
        let l = lay_out(&b);
        assert!(l.holds_still(SidebarItem::Tab(t[1])));
        assert!(l.clear.is_none(), "nothing loose is left to clear");
    }

    #[test]
    fn a_folded_folder_shows_both_rows_of_the_split_on_the_page() {
        let (mut b, t) = browser(3);
        let f = b.new_folder(&t[..2], Section::Tabs, None).unwrap().unwrap();
        b.split(t[0], t[1]).unwrap();
        b.toggle_folder(f);
        b.activate(t[1]).unwrap();
        let block = lay_out(&b).split_block(t[0]).unwrap();
        assert!(block.x > SIDEBAR_PAD, "indented with the folder");
        b.activate(t[2]).unwrap();
        assert_eq!(lay_out(&b).split_block(t[0]), None);
    }

    #[test]
    fn in_the_strip_they_sit_side_by_side() {
        let (mut b, t) = browser(3);
        b.split(t[0], t[2]).unwrap();
        let l = layout_strip(b.active_space(), b.essentials(), 1000.0, 20.0, None);
        let (left, right) = (row(&l, t[0]), row(&l, t[2]));
        assert_eq!(left.max_x(), right.x);
        let block = l.split_block(t[0]).unwrap();
        assert_eq!(block.max_x() + ROW_GAP, row(&l, t[1]).x);
    }
}
