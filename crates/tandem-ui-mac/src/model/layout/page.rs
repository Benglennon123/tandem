//! Geometry of one space's page in the sidebar: the Essentials grid, rows, hits
//! and drop targets.
//!
//! The grid is the same in every space, so every page lays it out in the same
//! place. The AppKit layer draws it once, above the pages, so it holds still
//! while spaces slide.

use tandem_core::TabId;

use super::essentials::EssentialsGrid;
use super::{
    CLOSE_SIZE, GROUP_GAP, HEADER_HEIGHT, ROW_GAP, ROW_HEIGHT, Rect, SIDEBAR_PAD, SPACE_TOP, listed,
};
use crate::model::browser::{FolderId, Section, Space};
use crate::model::split::SplitPair;
use crate::tokens::space;

/// Width of the "Clear" button at the right end of a clearable group header.
pub const CLEAR_WIDTH: f64 = 44.0;
/// The band left under the address bar while the Essentials grid is empty. A
/// tab dropped there starts the grid.
const EMPTY_GRID_BAND: f64 = space::S8;
/// Thickness of the insertion line a dragged tab shows where it will land.
pub const DROP_LINE: f64 = 2.0;

/// Something drawn in a space's sidebar page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarItem {
    /// The header of a group. Clicking it folds the group.
    Header(Section),
    /// A tab row.
    Tab(TabId),
    /// A tile in the Essentials grid.
    Essential(TabId),
    /// The header of a folder in the Pinned section or tab list. Clicking it folds the folder.
    Folder(FolderId),
    /// The new tab row above the groups.
    NewTab,
}

impl SidebarItem {
    /// The tab this item shows, if any: a row or a tile.
    #[must_use]
    pub fn tab(self) -> Option<TabId> {
        match self {
            Self::Tab(t) | Self::Essential(t) => Some(t),
            Self::Header(_) | Self::Folder(_) | Self::NewTab => None,
        }
    }

    /// True for a tile in the Essentials grid.
    #[must_use]
    pub fn is_tile(self) -> bool {
        matches!(self, Self::Essential(_))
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
pub(super) struct Gap {
    pub(super) section: Section,
    /// Index of the gap in its section: 0 is above the first row.
    pub(super) index: usize,
    /// Pinned and Tabs only: the folder a tab dropped here joins. `None` lands it loose.
    pub(super) folder: Option<FolderId>,
    /// Where the pointer aims to pick this gap.
    pub(super) aim: f64,
    /// Where the insertion line is drawn.
    pub(super) line: f64,
    /// How far the line sits in from the left, for gaps inside a folder.
    pub(super) indent: f64,
    /// Pinned and Tabs only: a gap between top level entries, where a folder may land.
    pub(super) top: bool,
}

impl Gap {
    pub(super) fn plain(section: Section, index: usize, aim: f64, line: f64) -> Self {
        Self {
            section,
            index,
            folder: None,
            aim,
            line,
            indent: 0.0,
            top: false,
        }
    }

    /// A gap between top level entries of a section, where a folder may land.
    pub(super) fn top(section: Section, index: usize, aim: f64, line: f64) -> Self {
        Self {
            top: true,
            ..Self::plain(section, index, aim, line)
        }
    }
}

/// Where a dragged tab will land, and the insertion line that shows it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DropTarget {
    /// Section it lands in.
    pub section: Section,
    /// Index in that section once it has moved, for `Browser::move_to`.
    pub index: usize,
    /// Pinned and Tabs only: the folder it joins, for `Browser::move_to_folder`.
    pub folder: Option<FolderId>,
    /// The insertion line.
    pub line: Rect,
}

/// Geometry of one space's page in the sidebar.
#[derive(Debug, Clone, PartialEq)]
pub struct SpaceLayout {
    /// Headers and rows, in drawing order.
    pub items: Vec<(SidebarItem, Rect)>,
    /// Bottom of the last item.
    pub height: f64,
    /// Where your tabs' list starts, under the "New tab" row. Everything above
    /// it holds still. Rows scrolled above it are hidden and take no clicks.
    pub list_top: f64,
    /// How far the list is scrolled, already applied to every row in it.
    pub scroll: f64,
    /// How many of `items` hold still above the list. The rest scroll.
    pub fixed: usize,
    /// How many of the drop gaps hold still above the list.
    pub(super) fixed_gaps: usize,
    /// The "Clear" button, on a clearable group with tabs in it.
    pub clear: Option<(Section, Rect)>,
    /// The Essentials grid, when the window has any.
    pub grid: Option<EssentialsGrid>,
    /// The agent tabs, hairline band included, once an agent has a tab in this space.
    pub agents: Option<Rect>,
    /// The splits whose two rows show together, as a group.
    pub splits: Vec<SplitPair>,
    pub(super) gaps: Vec<Gap>,
    /// The folder of each tab in a folder, by section and index.
    pub(super) foldered: Vec<((Section, usize), FolderId)>,
    pub(super) inner: f64,
    /// In the tab strip: how the row lies. Gaps then aim and draw along `x`.
    /// `None` in the sidebar, where they run along `y`.
    pub(super) cross: Option<Across>,
}

/// How the tab strip's row lies, in page coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Across {
    /// Top of the row.
    pub(super) top: f64,
    /// Height of the row.
    pub(super) height: f64,
    /// Left and right edge of the list, which shows and scrolls your tabs.
    pub(super) list: (f64, f64),
    /// Where the list's last item ends before any scroll.
    pub(super) end: f64,
    /// The agent tabs hold still at the row's right end, rather than scroll.
    pub(super) agents_hold: bool,
}

/// Lays out one space's page for a sidebar width: the Essentials it shows,
/// pinned tabs, a hairline, the new tab row and your tabs, then the
/// agent tabs under a hairline. An empty grid takes no room.
#[must_use]
pub fn layout_space(page: &Space, essentials: &[TabId], width: f64) -> SpaceLayout {
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let mut y = SPACE_TOP;
    let mut items = Vec::with_capacity(page.len() + essentials.len() + 8);
    let mut gaps = Vec::with_capacity(page.len() + 8);
    let grid = (!essentials.is_empty()).then(|| EssentialsGrid::new(essentials.len(), width, y));
    if let Some(grid) = &grid {
        for (id, tile) in essentials.iter().zip(&grid.tiles) {
            items.push((SidebarItem::Essential(*id), *tile));
        }
        y = grid.area.max_y() + space::S12;
    }
    if grid.is_none() {
        // No tiles yet: the band under the address bar takes a drop that starts the grid.
        gaps.push(Gap::plain(
            Section::Essentials,
            0,
            y,
            y + EMPTY_GRID_BAND / 2.0 - 1.0,
        ));
        y += EMPTY_GRID_BAND;
    }

    let mut clear = None;
    let mut agents_rect = None;

    // Pinned tabs come first, with no header of their own.
    let pinned_top = y;
    y = listed::lay_out(page, Section::Pinned, None, y, inner, &mut items, &mut gaps);
    if y > pinned_top {
        y += GROUP_GAP - ROW_GAP;
    }

    // One hairline parts pinned tabs from yours. It takes "Clear" on hover, and
    // drops: its upper half pins a tab when nothing is pinned yet, its lower half
    // starts your tabs.
    let rule = Rect::new(SIDEBAR_PAD, y, inner, HEADER_HEIGHT);
    items.push((SidebarItem::Header(Section::Tabs), rule));
    if page.section(Section::Pinned).is_empty() {
        gaps.push(Gap::top(Section::Pinned, 0, rule.y, rule.center().1));
    }
    let tabs = page.section(Section::Tabs);
    // "Clear" closes loose tabs only, so a list of folders alone has nothing to clear.
    if tabs.iter().any(|t| page.is_clearable(*t)) {
        let button = Rect::new(rule.max_x() - CLEAR_WIDTH, rule.y, CLEAR_WIDTH, rule.height);
        clear = Some((Section::Tabs, button));
    }
    y += HEADER_HEIGHT;

    items.push((
        SidebarItem::NewTab,
        Rect::new(SIDEBAR_PAD, y, inner, ROW_HEIGHT),
    ));
    y += ROW_HEIGHT + ROW_GAP;
    // Your tabs scroll under the "New tab" row. Everything above holds still.
    let list_top = y - ROW_GAP;
    let fixed = items.len();
    // The first gap aims at the hairline, so it holds still too.
    let fixed_gaps = gaps.len() + 1;
    let first = Some((rule.max_y(), y - ROW_GAP / 2.0));
    y = listed::lay_out(page, Section::Tabs, first, y, inner, &mut items, &mut gaps);
    y += GROUP_GAP - ROW_GAP;

    // Agent tabs appear under their hairline once an agent opens one.
    let agents = page.section(Section::Agents);
    if agents.iter().any(|t| page.rows_at(*t) != [None, None]) {
        let rect = super::agents::lay_out(page, agents, y, inner, &mut items, &mut gaps);
        y = rect.max_y() + GROUP_GAP;
        agents_rect = Some(rect);
    }
    SpaceLayout {
        splits: super::split_group::shown(page, &items),
        items,
        height: y,
        list_top,
        scroll: 0.0,
        fixed,
        fixed_gaps,
        clear,
        grid,
        agents: agents_rect,
        gaps,
        foldered: foldered(page),
        inner,
        cross: None,
    }
}

impl SpaceLayout {
    /// True for the tab strip, where items run across rather than down.
    #[must_use]
    pub fn is_across(&self) -> bool {
        self.cross.is_some()
    }

    /// The coordinate drop gaps aim along: `x` in the strip, `y` in the sidebar.
    fn along(&self, x: f64, y: f64) -> f64 {
        if self.is_across() { x } else { y }
    }

    /// True where the list shows. Outside it, rows scrolled there are hidden
    /// and take no clicks.
    pub(super) fn in_list(&self, x: f64, y: f64) -> bool {
        match self.cross {
            Some(c) => (c.list.0..c.list.1).contains(&x),
            None => y >= self.list_top,
        }
    }

    /// The drop gaps in view: those outside the list, and those in it not
    /// scrolled out of it.
    fn shown_gaps(&self) -> impl Iterator<Item = &Gap> {
        self.gaps
            .iter()
            .enumerate()
            .filter(|(i, g)| {
                *i < self.fixed_gaps
                    || match self.cross {
                        // A gap at either end sits just past the tabs beside it.
                        Some(c) => g.line >= c.list.0 - ROW_GAP && g.line <= c.list.1 + ROW_GAP,
                        None => g.aim >= self.list_top,
                    }
            })
            .map(|(_, g)| g)
    }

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
        // Outside the list, rows scrolled there take no clicks.
        let in_list = self.in_list(x, y);
        let (_, (item, rect)) = self
            .items
            .iter()
            .enumerate()
            .find(|(i, (_, r))| (in_list || *i < self.fixed) && r.contains(x, y))?;
        match item {
            // A tab too narrow for its title, a pinned icon in the strip, has no close.
            SidebarItem::Tab(id)
                if x >= rect.max_x() - CLOSE_SIZE && rect.width > 2.0 * CLOSE_SIZE =>
            {
                Some(SidebarHit::Close(*id))
            }
            other => Some(SidebarHit::Item(*other)),
        }
    }

    /// Where a tab dragged to `x`, `y` would land. Over the Essentials grid it
    /// takes the slot under the point. Elsewhere it takes the gap nearest `y`, or
    /// `x` in the strip, in a section that takes it. Agent tabs land only in the agent group, and the
    /// human's tabs only outside it. `from` is where the tab sits now. Dropping it
    /// right back there is no move, so that returns `None`.
    #[must_use]
    pub fn drop_target(
        &self,
        x: f64,
        y: f64,
        agent: bool,
        from: Option<(Section, usize)>,
    ) -> Option<DropTarget> {
        self.land(x, y, agent, from, false)
    }

    /// Where a row pulled out of its split's group would land. As
    /// [`Self::drop_target`], but back where it came from counts too, as it
    /// leaves the group either way.
    #[must_use]
    pub fn pull_out_target(
        &self,
        x: f64,
        y: f64,
        agent: bool,
        from: Option<(Section, usize)>,
    ) -> Option<DropTarget> {
        self.land(x, y, agent, from, true)
    }

    fn land(
        &self,
        x: f64,
        y: f64,
        agent: bool,
        from: Option<(Section, usize)>,
        leaving: bool,
    ) -> Option<DropTarget> {
        let from_folder = from.and_then(|from| {
            self.foldered
                .iter()
                .find(|(at, _)| *at == from)
                .map(|(_, f)| *f)
        });
        if let Some(grid) = self.grid.as_ref().filter(|g| !agent && g.takes_drop(x, y)) {
            let slot = grid.insert_index(x, y);
            let index = settle(Section::Essentials, slot, None, from, None, leaving)?;
            return Some(DropTarget {
                section: Section::Essentials,
                index,
                folder: None,
                line: grid.line(slot, DROP_LINE),
            });
        }
        let at = self.along(x, y);
        let gap = self
            .shown_gaps()
            .filter(|g| g.section.accepts(agent))
            .min_by(|a, b| (a.aim - at).abs().total_cmp(&(b.aim - at).abs()))?;
        let index = settle(
            gap.section,
            gap.index,
            gap.folder,
            from,
            from_folder,
            leaving,
        )?;
        Some(DropTarget {
            section: gap.section,
            index,
            folder: gap.folder,
            line: self.line(gap),
        })
    }

    /// Where a dragged folder would land: the gap between top level entries of
    /// the Pinned section or the tab list nearest `y`, or `x` in the strip. The
    /// index counts the section without the folder's own tabs, for
    /// `Browser::move_folder`. `from` is the section and index of the folder's
    /// first tab and `len` its number of tabs. Dropping it back in place
    /// returns `None`.
    #[must_use]
    pub fn folder_drop_target(
        &self,
        x: f64,
        y: f64,
        from: (Section, usize),
        len: usize,
    ) -> Option<DropTarget> {
        let at = self.along(x, y);
        let gap = self
            .shown_gaps()
            .filter(|g| g.top)
            .min_by(|a, b| (a.aim - at).abs().total_cmp(&(b.aim - at).abs()))?;
        let (section, start) = from;
        let same = gap.section == section;
        if same && (gap.index == start || gap.index == start + len) {
            return None;
        }
        let index = if same && gap.index > start {
            gap.index - len
        } else {
            gap.index
        };
        Some(DropTarget {
            section: gap.section,
            index,
            folder: None,
            line: self.line(gap),
        })
    }

    fn line(&self, gap: &Gap) -> Rect {
        if let Some(c) = self.cross {
            // Upright, between two tabs in the strip.
            let x = (gap.line - DROP_LINE / 2.0).round();
            return Rect::new(x, c.top, DROP_LINE, c.height);
        }
        let inset = space::S8;
        Rect::new(
            SIDEBAR_PAD + inset + gap.indent,
            (gap.line - DROP_LINE / 2.0).round(),
            (self.inner - 2.0 * inset - gap.indent).max(0.0),
            DROP_LINE,
        )
    }
}

/// Each tab in a folder, by section and index, with its folder.
pub(super) fn foldered(page: &Space) -> Vec<((Section, usize), FolderId)> {
    Section::ALL
        .into_iter()
        .filter(|s| s.holds_folders())
        .flat_map(|s| {
            page.section(s)
                .iter()
                .enumerate()
                .filter_map(move |(i, t)| page.folder_of(*t).map(|f| ((s, i), f)))
        })
        .collect()
}

/// The index a tab dropped in gap `index` of `section` ends up at once it has
/// left `from`, or `None` when that is where it already is, in the same folder,
/// unless it is `leaving` a group.
fn settle(
    section: Section,
    index: usize,
    folder: Option<FolderId>,
    from: Option<(Section, usize)>,
    from_folder: Option<FolderId>,
    leaving: bool,
) -> Option<usize> {
    match from {
        Some((s, at)) if s == section => {
            if !leaving && (index == at || index == at + 1) && folder == from_folder {
                return None;
            }
            Some(if index > at { index - 1 } else { index })
        }
        _ => Some(index),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;
    use crate::model::layout::{AGENT_ROW_HEIGHT, AGENT_RULE_BAND, FOLDER_INDENT};

    /// Where a dragged row's centre sits across the sidebar.
    const X: f64 = 120.0;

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
        l.drop_target(X, y, false, from)
            .map(|d| (d.section, d.index))
    }

    #[test]
    fn groups_stack_as_a_list() {
        let (b, ids) = space(2, 2);
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        let new_tab = l.rect_of(SidebarItem::NewTab).unwrap();
        let p0 = l.rect_of(SidebarItem::Tab(ids[0])).unwrap();
        let p1 = l.rect_of(SidebarItem::Tab(ids[1])).unwrap();
        let rule = l.rect_of(SidebarItem::Header(Section::Tabs)).unwrap();
        let w0 = l.rect_of(SidebarItem::Tab(ids[2])).unwrap();
        // Pinned tabs, the hairline, new tab, then your tabs. No space name.
        assert!((p0.y - SPACE_TOP - EMPTY_GRID_BAND).abs() < 1e-9);
        let order = [p0, p1, rule, new_tab, w0];
        assert_eq!(l.rect_of(SidebarItem::Header(Section::Pinned)), None);
        assert!(order.windows(2).all(|w| w[0].max_y() <= w[1].y));
        assert!(
            (p0.width - w0.width).abs() < 1e-9,
            "every tab is a full row"
        );
        assert!((p1.y - (p0.y + ROW_HEIGHT + ROW_GAP)).abs() < 1e-9);
        assert_eq!(l.agents, None);
    }

    #[test]
    fn agent_tabs_follow_yours_under_a_hairline() {
        let (mut b, ids) = space(0, 1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        let zone = l.agents.unwrap();
        let mine = l.rect_of(SidebarItem::Tab(ids[0])).unwrap();
        let row = l.rect_of(SidebarItem::Tab(agent)).unwrap();
        assert!(mine.max_y() < zone.y);
        assert!(
            (row.y - (zone.y + AGENT_RULE_BAND)).abs() < 1e-9,
            "the hairline band sits above the first agent tab"
        );
        assert!((row.height - AGENT_ROW_HEIGHT).abs() < 1e-9);
        assert!(
            (row.x - mine.x).abs() < 1e-9 && (row.width - mine.width).abs() < 1e-9,
            "agent tabs are full rows, like yours"
        );
        assert_eq!(l.rect_of(SidebarItem::Header(Section::Agents)), None);
        let to_agents = l.drop_target(X, 0.0, true, None).map(|d| d.section);
        assert_eq!(to_agents, Some(Section::Agents));
        let human = target(&l, row.center().1, None).map(|t| t.0);
        assert_eq!(
            human,
            Some(Section::Tabs),
            "your tabs stay out of the agent tabs"
        );
    }

    #[test]
    fn agent_tabs_keep_each_agent_together() {
        let (mut b, _) = space(0, 1);
        let c1 = b.open_agent_tab("claude", "https://a.test/", "");
        let x1 = b.open_agent_tab("codex", "https://b.test/", "");
        let c2 = b.open_agent_tab("claude", "https://c.test/", "");
        assert_eq!(b.active_space().section(Section::Agents), [c1, c2, x1]);
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        let r1 = l.rect_of(SidebarItem::Tab(c1)).unwrap();
        let r2 = l.rect_of(SidebarItem::Tab(c2)).unwrap();
        let r3 = l.rect_of(SidebarItem::Tab(x1)).unwrap();
        assert!((r2.y - (r1.y + AGENT_ROW_HEIGHT + ROW_GAP)).abs() < 1e-9);
        assert!(r2.max_y() < r3.y);
        let drop = l.drop_target(X, r2.max_y() + 1.0, true, Some((Section::Agents, 0)));
        assert_eq!(drop.map(|d| d.index), Some(1));
    }

    #[test]
    fn groups_never_fold_since_they_have_no_header() {
        let (mut b, ids) = space(1, 2);
        b.toggle_collapsed(Section::Tabs);
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        assert!(l.rect_of(SidebarItem::Tab(ids[2])).is_some());
        // Just under the hairline, a pinned tab lands first in your tabs.
        let rule = l.rect_of(SidebarItem::Header(Section::Tabs)).unwrap();
        assert_eq!(
            target(&l, rule.max_y(), Some((Section::Pinned, 0))),
            Some((Section::Tabs, 0))
        );
    }

    #[test]
    fn hit_finds_rows_close_buttons_and_clear() {
        let (b, ids) = space(0, 2);
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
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
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        assert_eq!(l.clear, None);
    }

    #[test]
    fn drop_lands_between_rows_and_skips_no_moves() {
        let (b, ids) = space(0, 3);
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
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
        // Up onto the hairline's top edge pins it, though nothing is pinned yet.
        let rule = l.rect_of(SidebarItem::Header(Section::Tabs)).unwrap();
        let up = l
            .drop_target(X, rule.y, false, Some((Section::Tabs, 2)))
            .unwrap();
        assert_eq!((up.section, up.index), (Section::Pinned, 0));
        assert!((up.line.center().1 - rule.center().1).abs() <= DROP_LINE);
        assert!((up.line.height - DROP_LINE).abs() < 1e-9);
        assert!(up.line.x > rule.x && up.line.max_x() < rule.max_x());
        // Far below everything, a human tab lands at the end of its own group.
        assert_eq!(target(&l, 9_000.0, None), Some((Section::Tabs, 3)));
        assert!(l.drop_target(X, 9_000.0, true, None).is_none());
    }

    #[test]
    fn essentials_sit_above_the_space_and_take_drops() {
        let (mut b, ids) = space(0, 3);
        let empty = layout_space(b.active_space(), b.essentials(), 240.0);
        assert!(empty.grid.is_none());
        // The band under the address bar starts the grid.
        let name_y = SPACE_TOP + 1.0;
        let start = empty.drop_target(X, name_y, false, Some((Section::Tabs, 1)));
        assert_eq!(
            start.map(|d| (d.section, d.index)),
            Some((Section::Essentials, 0))
        );
        assert!(
            empty.drop_target(X, name_y, true, None).map(|d| d.section)
                != Some(Section::Essentials)
        );

        b.add_essential(ids[0], 0).unwrap();
        b.add_essential(ids[1], 1).unwrap();
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        let tile = l.rect_of(SidebarItem::Essential(ids[0])).unwrap();
        assert!((tile.y - SPACE_TOP).abs() < 1e-9);
        let first = |l: &SpaceLayout| l.rect_of(SidebarItem::Header(Section::Tabs)).unwrap().y;
        assert!(tile.max_y() < first(&l), "the tabs move down");
        assert!(first(&empty) < first(&l));
        assert_eq!(
            l.hit(tile.x + 4.0, tile.y + 4.0),
            Some(SidebarHit::Item(SidebarItem::Essential(ids[0])))
        );
        // A row dropped on the second tile lands before it.
        let second = l.rect_of(SidebarItem::Essential(ids[1])).unwrap();
        let d = l
            .drop_target(
                second.x + 2.0,
                second.center().1,
                false,
                Some((Section::Tabs, 0)),
            )
            .unwrap();
        assert_eq!((d.section, d.index), (Section::Essentials, 1));
        assert!(
            d.line.height > d.line.width,
            "an upright line between tiles"
        );
        // A tile dragged back onto its own slot goes nowhere; out to the rows it leaves.
        assert!(
            l.drop_target(
                tile.center().0,
                tile.center().1,
                false,
                Some((Section::Essentials, 0))
            )
            .is_none()
        );
        let row = l.rect_of(SidebarItem::Tab(ids[2])).unwrap();
        let out = l
            .drop_target(X, row.y - 1.0, false, Some((Section::Essentials, 0)))
            .unwrap();
        assert_eq!((out.section, out.index), (Section::Tabs, 0));
    }

    #[test]
    fn folders_indent_their_tabs_and_show_the_active_one_when_folded() {
        let (mut b, ids) = space(3, 0);
        let f = b
            .new_folder(&ids[1..], Section::Pinned, Some("Trip"))
            .unwrap()
            .unwrap();
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        let loose = l.rect_of(SidebarItem::Tab(ids[0])).unwrap();
        let head = l.rect_of(SidebarItem::Folder(f)).unwrap();
        let inside = l.rect_of(SidebarItem::Tab(ids[2])).unwrap();
        assert!(loose.max_y() <= head.y && head.max_y() <= inside.y);
        assert!((inside.x - loose.x - FOLDER_INDENT).abs() < 1e-9);
        assert_eq!(
            l.hit(head.x + 4.0, head.y + 4.0),
            Some(SidebarHit::Item(SidebarItem::Folder(f)))
        );

        b.activate(ids[2]).unwrap();
        b.toggle_folder(f);
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        assert_eq!(l.rect_of(SidebarItem::Tab(ids[1])), None);
        assert!(
            l.rect_of(SidebarItem::Tab(ids[2])).is_some(),
            "the active tab stays"
        );
    }

    #[test]
    fn drops_join_or_leave_folders() {
        let (mut b, ids) = space(3, 1);
        let f = b
            .new_folder(&ids[1..3], Section::Pinned, None)
            .unwrap()
            .unwrap();
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        let head = l.rect_of(SidebarItem::Folder(f)).unwrap();
        let last = l.rect_of(SidebarItem::Tab(ids[2])).unwrap();
        let working = Some((Section::Tabs, 0));
        // On the header: into the folder, at its top.
        let d = l.drop_target(X, head.center().1, false, working).unwrap();
        assert_eq!(
            (d.section, d.index, d.folder),
            (Section::Pinned, 1, Some(f))
        );
        assert!(d.line.x > SIDEBAR_PAD + FOLDER_INDENT);
        // Low in the last row: the end of the folder. Just past it: loose, after it.
        let end = l
            .drop_target(X, last.max_y() - 6.0, false, working)
            .unwrap();
        assert_eq!((end.index, end.folder), (3, Some(f)));
        let after = l
            .drop_target(X, last.max_y() + 9.0, false, working)
            .unwrap();
        assert_eq!((after.index, after.folder), (3, None));
        // The last tab of the folder, dropped just after it, leaves the folder in place.
        let out = l
            .drop_target(X, last.max_y() + 9.0, false, Some((Section::Pinned, 2)))
            .unwrap();
        assert_eq!((out.index, out.folder), (2, None));
        assert!(
            l.drop_target(X, last.max_y() - 6.0, false, Some((Section::Pinned, 2)))
                .is_none()
        );
        // The folder itself moves between top level entries only.
        let up = l
            .folder_drop_target(X, 0.0, (Section::Pinned, 1), 2)
            .unwrap();
        assert_eq!(up.index, 0);
        assert!(
            l.folder_drop_target(X, head.y, (Section::Pinned, 1), 2)
                .is_none(),
            "already there"
        );
    }

    #[test]
    fn folders_in_the_tab_list_indent_and_take_drops() {
        let (mut b, ids) = space(1, 3);
        let f = b
            .new_folder(&ids[2..4], Section::Tabs, Some("Shop"))
            .unwrap()
            .unwrap();
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        let head = l.rect_of(SidebarItem::Folder(f)).unwrap();
        let inside = l.rect_of(SidebarItem::Tab(ids[3])).unwrap();
        let loose = l.rect_of(SidebarItem::Tab(ids[1])).unwrap();
        assert!(head.y > loose.y);
        assert!((inside.x - loose.x - FOLDER_INDENT).abs() < 1e-9);
        // A pinned tab dropped on the header joins the folder in the tab list.
        let pinned = Some((Section::Pinned, 0));
        let d = l.drop_target(X, head.center().1, false, pinned).unwrap();
        assert_eq!((d.section, d.index, d.folder), (Section::Tabs, 1, Some(f)));
        assert!(l.clear.is_some(), "a loose tab is left to clear");
        // The folder moves up into Pinned, above the pinned tab.
        let up = l.folder_drop_target(X, 0.0, (Section::Tabs, 1), 2).unwrap();
        assert_eq!((up.section, up.index), (Section::Pinned, 0));
        assert!(
            l.folder_drop_target(X, head.y, (Section::Tabs, 1), 2)
                .is_none(),
            "already there"
        );
        // Nothing to clear once every tab sits in a folder.
        b.close(ids[1]).unwrap();
        let l = layout_space(b.active_space(), b.essentials(), 240.0);
        assert!(l.clear.is_none());
    }
}
