//! Scrolling your tabs in the sidebar. Essentials, pinned tabs, the hairline
//! and the "New tab" row hold still. The list under them moves up by the
//! offset in `model::sidebar_scroll`, and shows a scroll bar while it overflows.

use super::page::SpaceLayout;
use super::{Rect, SIDEBAR_PAD};
use crate::tokens::{HAIRLINE, space, tab_slope};

/// Width of the scroll bar beside the tab list.
pub const LIST_SCROLLER_WIDTH: f64 = 3.0;
/// The shortest the scroll bar gets, however long the list.
pub const LIST_SCROLLER_MIN: f64 = 24.0;

impl SpaceLayout {
    /// The layout with the tab list moved up by `scroll` points, or left in the
    /// tab strip. Its rows, drop gaps and the agent band move. Everything
    /// outside it stays.
    #[must_use]
    pub fn scrolled(mut self, scroll: f64) -> Self {
        if scroll == 0.0 {
            return self;
        }
        let across = self.is_across();
        let (dx, dy) = if across { (scroll, 0.0) } else { (0.0, scroll) };
        for (_, rect) in &mut self.items[self.fixed..] {
            *rect = rect.offset(-dx, -dy);
        }
        for gap in &mut self.gaps[self.fixed_gaps..] {
            gap.aim -= scroll;
            gap.line -= scroll;
        }
        if let Some(rect) = &mut self.agents
            && !self.cross.is_some_and(|c| c.agents_hold)
        {
            *rect = rect.offset(-dx, -dy);
        }
        self.height -= dy;
        self.scroll += scroll;
        self
    }

    /// The farthest the list scrolls when its visible part ends at `bottom`,
    /// in page coordinates. The end keeps room for the slope under an active
    /// last tab.
    #[must_use]
    pub fn max_scroll(&self, bottom: f64) -> f64 {
        (self.height + self.scroll + tab_slope::RISE - bottom).max(0.0)
    }

    /// The scroll bar at the sidebar's right edge, `width` wide, when the list
    /// ending at `bottom` holds more than it shows. Its length is the share of
    /// the list in view, and it moves down as the list scrolls.
    #[must_use]
    pub fn list_scroller(&self, width: f64, bottom: f64) -> Option<Rect> {
        let max = self.max_scroll(bottom);
        if max <= 0.0 || self.is_across() {
            return None;
        }
        let visible = (bottom - self.list_top).max(0.0);
        let track = (visible - 2.0 * space::S4).max(0.0);
        let length = (track * visible / (visible + max))
            .max(LIST_SCROLLER_MIN)
            .min(track);
        let y = self.list_top + space::S4 + (track - length) * (self.scroll / max).clamp(0.0, 1.0);
        let x = width - (SIDEBAR_PAD + LIST_SCROLLER_WIDTH) / 2.0;
        Some(Rect::new(x, y, LIST_SCROLLER_WIDTH, length))
    }

    /// The hairline along the list's top while rows are scrolled under it,
    /// inset like the hairline over your tabs.
    #[must_use]
    pub fn list_edge(&self) -> Option<Rect> {
        (self.scroll > 0.0 && !self.is_across()).then(|| {
            Rect::new(
                SIDEBAR_PAD + space::S8,
                self.list_top,
                (self.inner - 2.0 * space::S8).max(0.0),
                HAIRLINE,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;
    use crate::model::browser::Section;
    use crate::model::layout::{SidebarHit, SidebarItem, layout_space};

    const WIDTH: f64 = 240.0;

    fn browser(pinned: usize, tabs: usize, essentials: usize) -> Browser {
        let mut b = Browser::default();
        let ids: Vec<_> = (0..pinned + tabs + essentials)
            .map(|i| b.open_tab(format!("https://t{i}.test/"), ""))
            .collect();
        for id in &ids[..pinned] {
            b.set_pinned(*id, true).unwrap();
        }
        for (i, id) in ids[pinned + tabs..].iter().enumerate() {
            b.add_essential(*id, i).unwrap();
        }
        b
    }

    #[test]
    fn only_your_tabs_move() {
        let b = browser(3, 30, 2);
        let plain = layout_space(b.active_space(), b.essentials(), WIDTH);
        let new_tab = plain.rect_of(SidebarItem::NewTab).unwrap();
        assert_eq!(plain.list_top, new_tab.max_y());
        let moved = plain.clone().scrolled(100.0);
        for (n, ((item, a), (_, z))) in plain.items.iter().zip(&moved.items).enumerate() {
            let dy = if n < plain.fixed { 0.0 } else { 100.0 };
            assert_eq!(z.y, a.y - dy, "{item:?}");
            // Tiles, pinned tabs, the hairline and "New tab" hold still.
            let still = matches!(
                item,
                SidebarItem::Essential(_) | SidebarItem::Header(_) | SidebarItem::NewTab
            ) || b
                .active_space()
                .section(Section::Pinned)
                .contains(&item.tab().unwrap());
            assert_eq!(n < plain.fixed, still, "{item:?}");
        }
        assert_eq!(moved.clear, plain.clear);
        assert_eq!(moved.max_scroll(500.0), plain.max_scroll(500.0));
    }

    #[test]
    fn a_short_list_has_nothing_to_scroll() {
        let b = browser(0, 2, 0);
        let l = layout_space(b.active_space(), b.essentials(), WIDTH);
        assert_eq!(l.max_scroll(900.0), 0.0);
        assert_eq!(l.list_scroller(WIDTH, 900.0), None);
        assert_eq!(l.list_edge(), None);
        assert!(l.max_scroll(l.height - 50.0) > 49.0);
    }

    #[test]
    fn rows_scrolled_under_new_tab_take_no_clicks() {
        let b = browser(2, 30, 0);
        let plain = layout_space(b.active_space(), b.essentials(), WIDTH);
        let new_tab = plain.rect_of(SidebarItem::NewTab).unwrap();
        let moved = plain.scrolled(200.0);
        // "New tab" still answers, though rows slid under it.
        let (x, y) = new_tab.center();
        assert_eq!(moved.hit(x, y), Some(SidebarHit::Item(SidebarItem::NewTab)));
        // In the list, the row now there answers.
        let (row, rect) = moved.items[moved.fixed..]
            .iter()
            .find(|(_, r)| r.y >= moved.list_top)
            .copied()
            .unwrap();
        assert_eq!(
            moved.hit(rect.x + 4.0, rect.center().1),
            Some(SidebarHit::Item(row))
        );
    }

    #[test]
    fn drops_follow_the_scroll() {
        let b = browser(2, 30, 0);
        let plain = layout_space(b.active_space(), b.essentials(), WIDTH);
        let moved = plain.clone().scrolled(120.0);
        let at = |l: &SpaceLayout, y| {
            l.drop_target(120.0, y, false, None)
                .map(|d| (d.section, d.index, d.line.y))
        };
        let y = 600.0;
        let (section, index, line) = at(&plain, y).unwrap();
        assert_eq!(at(&moved, y - 120.0), Some((section, index, line - 120.0)));
        assert_eq!(section, Section::Tabs);
        // Pinned drops hold still.
        let pinned = plain
            .rect_of(SidebarItem::Tab(b.active_space().pinned()[0]))
            .unwrap();
        assert_eq!(at(&moved, pinned.y), at(&plain, pinned.y));
    }

    #[test]
    fn the_scroll_bar_runs_the_length_of_the_list() {
        let b = browser(0, 40, 0);
        let plain = layout_space(b.active_space(), b.essentials(), WIDTH);
        let bottom = 700.0;
        let max = plain.max_scroll(bottom);
        let first = plain.list_scroller(WIDTH, bottom).unwrap();
        assert_eq!(first.y, plain.list_top + space::S4);
        assert!(first.height >= LIST_SCROLLER_MIN);
        assert!(first.max_x() <= WIDTH);
        let last = plain
            .clone()
            .scrolled(max)
            .list_scroller(WIDTH, bottom)
            .unwrap();
        assert!((last.max_y() - (bottom - space::S4)).abs() < 1e-9);
        assert_eq!(last.height, first.height);
        assert!(plain.scrolled(1.0).list_edge().is_some());
    }
}
