//! Geometry of one space's page in the sidebar: rows, hits and drop targets.

use tandem_core::TabId;

use super::{
    CLOSE_SIZE, GROUP_GAP, GROUP_HEIGHT, HEADER_HEIGHT, ROW_GAP, ROW_HEIGHT, Rect, SIDEBAR_PAD,
    SPACE_TOP,
};
use crate::model::browser::{Section, Space};
use crate::tokens::space;

/// Width of the "Clear" button at the right end of a clearable group header.
pub const CLEAR_WIDTH: f64 = 44.0;
/// Thickness of the insertion line a dragged tab shows where it will land.
pub const DROP_LINE: f64 = 2.0;

/// Something drawn in a space's sidebar page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarItem {
    /// The header of a group. Clicking it folds the group.
    Header(Section),
    /// A tab row.
    Tab(TabId),
    /// The new tab row above the groups.
    NewTab,
}

impl SidebarItem {
    /// The tab this item shows, if any.
    #[must_use]
    pub fn tab(self) -> Option<TabId> {
        match self {
            Self::Tab(t) => Some(t),
            Self::Header(_) | Self::NewTab => None,
        }
    }
}

/// What a point in the sidebar lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarHit {
    /// A header or row.
    Item(SidebarItem),
    /// The close button of a tab row.
    Close(TabId),
    /// The "Clear" button of a group header.
    Clear(Section),
}

/// A gap between rows a dragged tab can land in.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Gap {
    section: Section,
    /// Index of the gap in its section: 0 is above the first row.
    index: usize,
    /// Where the pointer aims to pick this gap.
    aim: f64,
    /// Where the insertion line is drawn.
    line: f64,
}

/// Where a dragged tab will land, and the insertion line that shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropTarget {
    /// Section it lands in.
    pub section: Section,
    /// Index in that section once it has moved, for `Browser::move_to`.
    pub index: usize,
    /// The insertion line.
    pub line: Rect,
}

/// Geometry of one space's page in the sidebar.
#[derive(Debug, Clone, PartialEq)]
pub struct SpaceLayout {
    /// Where the space name goes.
    pub header: Rect,
    /// Headers and rows, in drawing order.
    pub items: Vec<(SidebarItem, Rect)>,
    /// Bottom of the last item.
    pub height: f64,
    /// The "Clear" button, on a clearable group with tabs in it.
    pub clear: Option<(Section, Rect)>,
    gaps: Vec<Gap>,
    inner: f64,
}

/// Lays out one space's page for a sidebar width: the space name, the new
/// tab row, then each group's header and, unless folded, its tabs.
#[must_use]
pub fn layout_space(page: &Space, width: f64) -> SpaceLayout {
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let mut y = SPACE_TOP;
    let header = Rect::new(SIDEBAR_PAD + 6.0, y, inner - 6.0, HEADER_HEIGHT);
    y += HEADER_HEIGHT + 4.0;

    let mut items = Vec::with_capacity(page.len() + 4);
    let mut gaps = Vec::with_capacity(page.len() + 6);
    let mut clear = None;
    items.push((
        SidebarItem::NewTab,
        Rect::new(SIDEBAR_PAD, y, inner, ROW_HEIGHT),
    ));
    y += ROW_HEIGHT + GROUP_GAP;

    for section in Section::ALL {
        let tabs = page.section(section);
        // The agent group appears once an agent opens a tab.
        if section.holds_agents() && tabs.is_empty() {
            continue;
        }
        let collapsed = page.is_collapsed(section);
        let head = Rect::new(SIDEBAR_PAD, y, inner, GROUP_HEIGHT);
        items.push((SidebarItem::Header(section), head));
        if section.clearable() && !tabs.is_empty() {
            let button = Rect::new(head.max_x() - CLEAR_WIDTH, head.y, CLEAR_WIDTH, head.height);
            clear = Some((section, button));
        }
        // The header takes a drop too: into a folded or empty group, or on top.
        gaps.push(Gap {
            section,
            index: if collapsed { tabs.len() } else { 0 },
            aim: head.center().1,
            line: head.max_y() + 1.0,
        });
        y += GROUP_HEIGHT + 2.0;
        if !collapsed {
            for (index, id) in tabs.iter().enumerate() {
                let row = Rect::new(SIDEBAR_PAD, y, inner, ROW_HEIGHT);
                items.push((SidebarItem::Tab(*id), row));
                let above = if index == 0 {
                    row.y - 1.0
                } else {
                    row.y - ROW_GAP / 2.0
                };
                gaps.push(Gap {
                    section,
                    index,
                    aim: above,
                    line: above,
                });
                y += ROW_HEIGHT + ROW_GAP;
            }
            if !tabs.is_empty() {
                let below = y - ROW_GAP / 2.0;
                gaps.push(Gap {
                    section,
                    index: tabs.len(),
                    aim: below,
                    line: below,
                });
            }
        }
        y += GROUP_GAP;
    }
    SpaceLayout {
        header,
        items,
        height: y,
        clear,
        gaps,
        inner,
    }
}

impl SpaceLayout {
    /// Frame of an item.
    #[must_use]
    pub fn rect_of(&self, item: SidebarItem) -> Option<Rect> {
        self.items.iter().find(|(i, _)| *i == item).map(|(_, r)| *r)
    }

    /// What lies under a point.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Option<SidebarHit> {
        if let Some((section, rect)) = self.clear
            && rect.contains(x, y)
        {
            return Some(SidebarHit::Clear(section));
        }
        let (item, rect) = self.items.iter().find(|(_, r)| r.contains(x, y))?;
        match item {
            SidebarItem::Tab(id) if x >= rect.max_x() - CLOSE_SIZE => Some(SidebarHit::Close(*id)),
            other => Some(SidebarHit::Item(*other)),
        }
    }

    /// Where a tab dragged to height `y` would land: the gap nearest `y`, in a
    /// section that takes it. Agent tabs land only in the agent group, and the
    /// human's tabs only outside it. `from` is where the tab sits now. Dropping it
    /// right back there is no move, so that returns `None`.
    #[must_use]
    pub fn drop_target(
        &self,
        y: f64,
        agent: bool,
        from: Option<(Section, usize)>,
    ) -> Option<DropTarget> {
        let gap = self
            .gaps
            .iter()
            .filter(|g| g.section.accepts(agent))
            .min_by(|a, b| (a.aim - y).abs().total_cmp(&(b.aim - y).abs()))?;
        let index = match from {
            Some((section, at)) if section == gap.section => {
                if gap.index == at || gap.index == at + 1 {
                    return None;
                }
                if gap.index > at {
                    gap.index - 1
                } else {
                    gap.index
                }
            }
            _ => gap.index,
        };
        let inset = space::S8;
        Some(DropTarget {
            section: gap.section,
            index,
            line: Rect::new(
                SIDEBAR_PAD + inset,
                (gap.line - DROP_LINE / 2.0).round(),
                (self.inner - 2.0 * inset).max(0.0),
                DROP_LINE,
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;

    fn space(pinned: usize, tabs: usize) -> (Browser, Vec<TabId>) {
        // Pinned tabs come first in `ids`, then working tabs.
        let mut b = Browser::default();
        let ids: Vec<TabId> = (0..pinned + tabs)
            .map(|i| b.open_tab(format!("https://t{i}.test/"), ""))
            .collect();
        for id in &ids[..pinned] {
            b.set_pinned(*id, true).unwrap();
        }
        (b, ids)
    }

    fn target(l: &SpaceLayout, y: f64, from: Option<(Section, usize)>) -> Option<(Section, usize)> {
        l.drop_target(y, false, from).map(|d| (d.section, d.index))
    }

    #[test]
    fn groups_stack_as_a_list() {
        let (b, ids) = space(2, 2);
        let l = layout_space(b.active_space(), 240.0);
        let new_tab = l.rect_of(SidebarItem::NewTab).unwrap();
        let pinned = l.rect_of(SidebarItem::Header(Section::Pinned)).unwrap();
        let p0 = l.rect_of(SidebarItem::Tab(ids[0])).unwrap();
        let p1 = l.rect_of(SidebarItem::Tab(ids[1])).unwrap();
        let working = l.rect_of(SidebarItem::Header(Section::Tabs)).unwrap();
        let w0 = l.rect_of(SidebarItem::Tab(ids[2])).unwrap();
        let order = [new_tab, pinned, p0, p1, working, w0];
        assert!(order.windows(2).all(|w| w[0].max_y() <= w[1].y));
        assert!(
            (p0.width - w0.width).abs() < 1e-9,
            "every tab is a full row"
        );
        assert!((p1.y - (p0.y + ROW_HEIGHT + ROW_GAP)).abs() < 1e-9);
        assert_eq!(l.rect_of(SidebarItem::Header(Section::Agents)), None);
    }

    #[test]
    fn agent_group_follows_the_tabs_once_an_agent_opens_one() {
        let (mut b, ids) = space(0, 1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        let l = layout_space(b.active_space(), 240.0);
        let head = l.rect_of(SidebarItem::Header(Section::Agents)).unwrap();
        let row = l.rect_of(SidebarItem::Tab(agent)).unwrap();
        assert!(l.rect_of(SidebarItem::Tab(ids[0])).unwrap().max_y() < head.y);
        assert!(head.max_y() <= row.y);
        let to_agents = l.drop_target(0.0, true, None).map(|d| d.section);
        assert_eq!(to_agents, Some(Section::Agents));
        let human = target(&l, row.center().1, None).map(|t| t.0);
        assert_eq!(
            human,
            Some(Section::Tabs),
            "your tabs stay out of the agent group"
        );
    }

    #[test]
    fn folded_groups_take_drops_at_the_end() {
        let (mut b, ids) = space(1, 2);
        b.toggle_collapsed(Section::Tabs);
        let l = layout_space(b.active_space(), 240.0);
        assert_eq!(l.rect_of(SidebarItem::Tab(ids[1])), None);
        let (_, y) = l
            .rect_of(SidebarItem::Header(Section::Tabs))
            .unwrap()
            .center();
        assert_eq!(
            target(&l, y, Some((Section::Pinned, 0))),
            Some((Section::Tabs, 2))
        );
    }

    #[test]
    fn hit_finds_rows_close_buttons_and_clear() {
        let (b, ids) = space(0, 2);
        let l = layout_space(b.active_space(), 240.0);
        let r = l.rect_of(SidebarItem::Tab(ids[1])).unwrap();
        assert_eq!(
            l.hit(r.x + 5.0, r.y + 5.0),
            Some(SidebarHit::Item(SidebarItem::Tab(ids[1])))
        );
        assert_eq!(
            l.hit(r.max_x() - 5.0, r.y + 5.0),
            Some(SidebarHit::Close(ids[1]))
        );
        assert_eq!(l.hit(r.x + 5.0, 2.0), None);
        let head = l.rect_of(SidebarItem::Header(Section::Tabs)).unwrap();
        assert_eq!(
            l.hit(head.max_x() - 4.0, head.y + 4.0),
            Some(SidebarHit::Clear(Section::Tabs))
        );
        assert_eq!(
            l.hit(head.x + 4.0, head.y + 4.0),
            Some(SidebarHit::Item(SidebarItem::Header(Section::Tabs)))
        );
    }

    #[test]
    fn empty_tab_group_has_no_clear() {
        let (b, _) = space(1, 0);
        let l = layout_space(b.active_space(), 240.0);
        assert_eq!(l.clear, None);
    }

    #[test]
    fn drop_lands_between_rows_and_skips_no_moves() {
        let (b, ids) = space(0, 3);
        let l = layout_space(b.active_space(), 240.0);
        let row = |i: usize| l.rect_of(SidebarItem::Tab(ids[i])).unwrap();
        // Dragging the first tab just below the last one moves it to the end.
        let below_last = row(2).max_y() + 1.0;
        assert_eq!(
            target(&l, below_last, Some((Section::Tabs, 0))),
            Some((Section::Tabs, 2))
        );
        // Between rows 1 and 2.
        let between = row(2).y - 1.0;
        assert_eq!(
            target(&l, between, Some((Section::Tabs, 0))),
            Some((Section::Tabs, 1))
        );
        // The gaps on either side of the tab itself go nowhere.
        assert_eq!(target(&l, row(1).y - 1.0, Some((Section::Tabs, 1))), None);
        assert_eq!(
            target(&l, row(1).max_y() + 1.0, Some((Section::Tabs, 1))),
            None
        );
        // Up into the pinned group, which is empty.
        let pinned = l.rect_of(SidebarItem::Header(Section::Pinned)).unwrap();
        let up = l
            .drop_target(pinned.y, false, Some((Section::Tabs, 2)))
            .unwrap();
        assert_eq!((up.section, up.index), (Section::Pinned, 0));
        assert!(up.line.y >= pinned.max_y() - DROP_LINE);
        assert!((up.line.height - DROP_LINE).abs() < 1e-9);
        assert!(up.line.x > pinned.x && up.line.max_x() < pinned.max_x());
        // Far below everything, a human tab lands at the end of its own group.
        assert_eq!(target(&l, 9_000.0, None), Some((Section::Tabs, 3)));
        assert!(l.drop_target(9_000.0, true, None).is_none());
    }
}
