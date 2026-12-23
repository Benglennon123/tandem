//! The tab row: one space's tabs, left to right.
//!
//! Essentials are square tiles and pinned tabs are icons. Your tabs share the
//! room left and end in a "+". Agent tabs keep the row's right end, after an
//! upright hairline, so agents stay in view however many tabs you have.
//!
//! Tabs shrink to [`STRIP_TAB_MIN`] and no further, so a title always reads.
//! Past that your tabs scroll, and the rest of the row holds still. When even
//! that leaves your tabs no room, agent tabs become icons, then pinned tabs
//! join the list, then agent tabs do, so nothing is ever out of reach.

use tandem_core::TabId;

use super::super::agents::AGENT_RULE_BAND;
use super::super::essentials::{ESSENTIAL_GAP, EssentialsGrid};
use super::super::page::{Across, Gap, SpaceLayout, foldered};
use super::super::{GROUP_GAP, ROW_GAP, Rect, SidebarItem, TRAFFIC_LIGHT_ZONE, split_group};
use super::{
    PART, STRIP_FOLDER_COUNT, STRIP_FOLDER_MAX, STRIP_FOLDER_MIN, STRIP_FOLDER_NAME, STRIP_ICON,
    STRIP_TAB_HEIGHT, STRIP_TAB_MAX, STRIP_TAB_MIN,
};
use crate::model::browser::{Section, SectionEntry, Space};

/// How far the aim of a gap at a folder's end moves into the tab beside it, so
/// "last in the folder" and "just after the folder" both stay reachable.
const NUDGE: f64 = STRIP_ICON / 4.0;
/// The least room your tabs scroll in before the rest of the row gives way.
const LIST_MIN: f64 = 2.0 * STRIP_TAB_MIN + ROW_GAP;
/// Room a label keeps around its words.
const LABEL_PAD: f64 = 4.0;
/// Rough width of a letter in a folder's name, in `body`. The model cannot
/// measure text, and a header a few points loose looks no different.
const LETTER: f64 = 7.5;
/// The same for letters outside ASCII, which may be full width.
const WIDE_LETTER: f64 = 13.0;

/// Frame of space `index` in the tab row, when `active` is shown, with a swipe
/// of `drag` points under way. Spaces sit side by side, as in the sidebar.
#[must_use]
pub fn strip_page_frame(index: usize, active: usize, tabs: Rect, drag: f64) -> Rect {
    #[allow(clippy::cast_precision_loss)]
    let slot = index as f64 - active as f64;
    Rect::new(slot * tabs.width + drag, 0.0, tabs.width, tabs.height)
}

/// How wide a folder header is for its name.
fn folder_width(name: &str) -> f64 {
    let words: f64 = name
        .chars()
        .map(|c| if c.is_ascii() { LETTER } else { WIDE_LETTER })
        .sum();
    (STRIP_FOLDER_NAME + words + LABEL_PAD + STRIP_FOLDER_COUNT)
        .ceil()
        .clamp(STRIP_FOLDER_MIN, STRIP_FOLDER_MAX)
}

/// What gives way in a crowded row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Crowding {
    /// Everything fits, or only your tabs scroll.
    None,
    /// Agent tabs are icons.
    AgentIcons,
    /// Pinned tabs scroll with yours too.
    PinnedScroll,
    /// Everything but Essentials scrolls.
    AllScroll,
}

/// Lays out one space's tabs across a tab row `width` wide, centred on
/// `center`. Your tabs and agents' share the room left, between
/// `STRIP_TAB_MIN` and `STRIP_TAB_MAX` wide each. `held` keeps them from
/// growing past that width, while you close one after another with the pointer.
#[must_use]
pub fn layout_strip(
    page: &Space,
    essentials: &[TabId],
    width: f64,
    center: f64,
    held: Option<f64>,
) -> SpaceLayout {
    let top = (center - STRIP_TAB_HEIGHT / 2.0).round();
    let row = |tab: f64, crowding| Row::place(page, essentials, top, tab, crowding);
    // Place once with no room for tabs, to learn what the rest takes.
    let bare = row(0.0, Crowding::None);
    let tab = if bare.flex() == 0 {
        STRIP_TAB_MAX
    } else {
        #[allow(clippy::cast_precision_loss)]
        let share = (width - bare.wants()) / bare.flex() as f64;
        share
            .min(held.unwrap_or(STRIP_TAB_MAX))
            .clamp(STRIP_TAB_MIN, STRIP_TAB_MAX)
            .floor()
    };
    let mut placed = row(tab, Crowding::None);
    if placed.wants() > width {
        for crowding in [
            Crowding::AgentIcons,
            Crowding::PinnedScroll,
            Crowding::AllScroll,
        ] {
            if placed.list_room(width) >= LIST_MIN {
                break;
            }
            placed = row(tab, crowding);
        }
    }
    placed.finish(page, width)
}

/// The three runs of the row, each placed on its own.
struct Row {
    /// Essentials and pinned tabs, which hold still.
    lead: Placer,
    /// What scrolls, from where `lead` ends.
    list: Placer,
    /// Agent tabs that hold still at the row's right end, placed from zero.
    agents: Option<Placer>,
}

impl Row {
    fn place(page: &Space, essentials: &[TabId], top: f64, tab: f64, crowding: Crowding) -> Self {
        let mut lead = Placer::new(top, tab, 0.0);
        lead.tiles(essentials);
        let pinned_scroll = crowding >= Crowding::PinnedScroll;
        if !pinned_scroll {
            lead.listed(page, Section::Pinned);
        }
        let mut list = Placer::new(top, tab, lead.x);
        if pinned_scroll {
            list.listed(page, Section::Pinned);
        }
        list.listed(page, Section::Tabs);

        let tabs = page.section(Section::Agents);
        let any = tabs.iter().any(|t| page.rows_at(*t) != [None, None]);
        let mut agents = None;
        if any && crowding == Crowding::AllScroll {
            list.agent_tabs(page, tabs);
        } else if any {
            let width = if crowding == Crowding::None {
                tab
            } else {
                STRIP_ICON
            };
            let mut run = Placer::new(top, width, 0.0);
            run.agent_tabs(page, tabs);
            agents = Some(run);
        }
        Self { lead, list, agents }
    }

    /// Tabs that share the room left.
    fn flex(&self) -> usize {
        self.lead.flex + self.list.flex + self.agents.as_ref().map_or(0, |a| a.flex)
    }

    /// Where the list ends, with nothing cut off.
    fn list_end(&self) -> f64 {
        if self.list.items.is_empty() {
            self.lead.x
        } else {
            self.list.x - ROW_GAP
        }
    }

    /// Room for the "+" and the agent tabs after the list.
    fn tail(&self) -> f64 {
        let agents = self.agents.as_ref().and_then(|a| a.agents);
        ROW_GAP + STRIP_ICON + agents.map_or(0.0, |a| GROUP_GAP + a.width)
    }

    /// How wide the row is with nothing cut off.
    fn wants(&self) -> f64 {
        self.list_end() + self.tail()
    }

    /// Room for the list in a row `width` wide.
    fn list_room(&self, width: f64) -> f64 {
        width - self.tail() - self.lead.x
    }

    fn finish(self, page: &Space, width: f64) -> SpaceLayout {
        let start = self.lead.x;
        let end = self.list_end();
        let list = (start, end.min(start + self.list_room(width).max(0.0)));
        let Self {
            lead,
            list: scrolls,
            agents,
        } = self;
        let mut items = lead.items;
        let mut gaps = lead.gaps;
        let plus = if end > start { list.1 + ROW_GAP } else { start };
        items.push((
            SidebarItem::NewTab,
            Rect::new(plus, lead.top, STRIP_ICON, STRIP_TAB_HEIGHT),
        ));
        let agents_hold = agents.is_some();
        let mut zone = scrolls.agents;
        if let Some(run) = agents
            && let Some(at) = run.agents
        {
            let shift = width - at.max_x();
            items.extend(run.items.iter().map(|(i, r)| (*i, r.offset(shift, 0.0))));
            gaps.extend(run.gaps.into_iter().map(|mut g| {
                g.aim += shift;
                g.line += shift;
                g
            }));
            zone = Some(at.offset(shift, 0.0));
        }
        let (fixed, fixed_gaps) = (items.len(), gaps.len());
        items.extend(scrolls.items);
        gaps.extend(scrolls.gaps);
        SpaceLayout {
            splits: split_group::shown(page, &items),
            items,
            height: TRAFFIC_LIGHT_ZONE,
            // Up and down, every point is in its row. The list runs across.
            list_top: f64::NEG_INFINITY,
            scroll: 0.0,
            fixed,
            fixed_gaps,
            clear: None,
            grid: lead.grid,
            agents: zone,
            gaps,
            foldered: foldered(page),
            inner: width,
            cross: Some(Across {
                top: lead.top,
                height: STRIP_TAB_HEIGHT,
                list,
                end,
                agents_hold,
            }),
        }
    }
}

/// Walks part of a space left to right, placing tabs `tab` wide.
struct Placer {
    top: f64,
    tab: f64,
    x: f64,
    /// Tabs placed, which share the room left.
    flex: usize,
    items: Vec<(SidebarItem, Rect)>,
    gaps: Vec<Gap>,
    grid: Option<EssentialsGrid>,
    agents: Option<Rect>,
}

impl Placer {
    fn new(top: f64, tab: f64, x: f64) -> Self {
        Self {
            top,
            tab,
            x,
            flex: 0,
            items: Vec::new(),
            gaps: Vec::new(),
            grid: None,
            agents: None,
        }
    }

    /// Places an item `width` wide at the pen and moves the pen past it.
    fn push(&mut self, item: SidebarItem, width: f64) -> Rect {
        let rect = Rect::new(self.x, self.top, width, STRIP_TAB_HEIGHT);
        self.items.push((item, rect));
        self.x += width + ROW_GAP;
        rect
    }

    fn tab(&mut self, id: TabId) -> Rect {
        self.flex += 1;
        self.push(SidebarItem::Tab(id), self.tab)
    }

    /// A pinned tab: its icon alone, as in a sidebar row's badge.
    fn icon(&mut self, id: TabId) -> Rect {
        self.push(SidebarItem::Tab(id), STRIP_ICON)
    }

    /// Where the gap before the next item sits.
    fn before(&self) -> f64 {
        self.x - ROW_GAP / 2.0
    }

    fn gap(&mut self, section: Section, index: usize, aim: f64, line: f64) {
        self.gaps.push(Gap::plain(section, index, aim, line));
    }

    fn tiles(&mut self, essentials: &[TabId]) {
        if essentials.is_empty() {
            return;
        }
        let side = STRIP_TAB_HEIGHT;
        let tiles: Vec<Rect> = (0..essentials.len())
            .map(|i| {
                #[allow(clippy::cast_precision_loss)]
                let x = self.x + i as f64 * (side + ESSENTIAL_GAP);
                Rect::new(x, self.top, side, side)
            })
            .collect();
        let end = tiles.last().map_or(self.x, Rect::max_x);
        for (id, tile) in essentials.iter().zip(&tiles) {
            self.items.push((SidebarItem::Essential(*id), *tile));
        }
        self.grid = Some(EssentialsGrid {
            columns: essentials.len(),
            gap: ESSENTIAL_GAP,
            area: Rect::new(self.x, self.top, end - self.x, side),
            slots: tiles.clone(),
            tiles,
        });
        self.x = end + GROUP_GAP;
    }

    /// The tabs and folders of the Pinned section, as icons, or of the tab
    /// list, as tabs, with the same drop gaps as in the sidebar. A folded
    /// folder still shows its active tab. The tab list always takes a drop.
    fn listed(&mut self, page: &Space, section: Section) {
        let pinned = section == Section::Pinned;
        let mut p = 0;
        let mut after_folder = false;
        let gap = |index, folder, aim, line, top| Gap {
            section,
            index,
            folder,
            aim,
            line,
            indent: 0.0,
            top,
        };
        let entries = page.entries(section);
        if entries.is_empty() {
            let before = self.before();
            // With nothing pinned, a tab pulled left past the first place pins.
            let aim = if pinned { before - NUDGE * 2.0 } else { before };
            self.gaps.push(gap(0, None, aim, before, true));
        }
        for entry in entries {
            if let SectionEntry::Tab(id) = entry
                && page.rows_at(id) == [None, None]
            {
                // It shows in its split's group, somewhere else.
                p += 1;
                continue;
            }
            let nudge = if after_folder { NUDGE } else { 0.0 };
            let before = self.before();
            self.gaps.push(gap(p, None, before + nudge, before, true));
            after_folder = false;
            let folder = match entry {
                SectionEntry::Tab(id) => {
                    self.place(page, id);
                    p += 1;
                    continue;
                }
                SectionEntry::Folder(f) => f,
            };
            let Some(f) = page.folder(folder) else {
                continue;
            };
            let (n, folded) = (f.tabs().len(), f.is_collapsed());
            let head = self.push(SidebarItem::Folder(folder), folder_width(f.name()));
            // The header takes a drop into the folder: first, or last when folded.
            let into = if folded { p + n } else { p };
            let line = head.max_x() + ROW_GAP / 2.0;
            self.gaps
                .push(gap(into, Some(folder), head.center().0, line, false));
            let shown: Vec<(usize, TabId)> = f
                .tabs()
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, t)| page.rows_at(*t) != [None, None])
                .filter(|(_, t)| !folded || page.is_on_page(*t))
                .collect();
            for (i, id) in shown {
                if !folded && i > 0 {
                    let before = self.before();
                    self.gaps
                        .push(gap(p + i, Some(folder), before, before, false));
                }
                self.place(page, id);
            }
            if !folded {
                let after = self.before();
                self.gaps
                    .push(gap(p + n, Some(folder), after - NUDGE, after, false));
                after_folder = true;
            }
            p += n;
        }
        if p > 0 {
            let after = self.before();
            let nudge = if after_folder { NUDGE } else { 0.0 };
            self.gaps.push(gap(p, None, after + nudge, after, true));
            if pinned {
                self.x += PART - ROW_GAP;
            }
        }
    }

    /// What shows at a listed tab's place: the tab, or both tabs of its split
    /// as one block. An icon when pinned, a tab otherwise.
    fn place(&mut self, page: &Space, tab: TabId) {
        let rows = page.rows_at(tab);
        for (n, id) in rows.into_iter().flatten().enumerate() {
            if n > 0 {
                // The two are one block, with no gap between them.
                self.x -= ROW_GAP;
            }
            if page.pinned().contains(&id) {
                self.icon(id);
            } else {
                self.tab(id);
            }
        }
    }

    /// The agent tabs, after an upright hairline in a band of their own. Each
    /// shows its title over the agent's status line, as in the sidebar.
    fn agent_tabs(&mut self, page: &Space, tabs: &[TabId]) {
        let start = self.x;
        self.x += AGENT_RULE_BAND;
        // Just after the hairline, a dragged tab lands first.
        let first = self.before();
        self.gap(Section::Agents, 0, start, first);
        for (index, id) in tabs.iter().enumerate() {
            if page.rows_at(*id) == [None, None] {
                continue;
            }
            if index > 0 {
                let before = self.before();
                self.gap(Section::Agents, index, before, before);
            }
            self.place(page, *id);
        }
        let after = self.before();
        self.gap(Section::Agents, tabs.len(), after, after);
        let end = self.x - ROW_GAP;
        self.agents = Some(Rect::new(start, self.top, end - start, STRIP_TAB_HEIGHT));
        self.x = end + ROW_GAP;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Browser;
    use crate::model::layout::SidebarHit;

    fn browser(pinned: usize, tabs: usize) -> (Browser, Vec<TabId>) {
        let mut b = Browser::default();
        let ids: Vec<TabId> = (0..pinned + tabs)
            .map(|i| b.open_tab(format!("https://t{i}.test/"), ""))
            .collect();
        for id in &ids[..pinned] {
            b.set_pinned(*id, true).unwrap();
        }
        (b, ids)
    }

    fn strip(b: &Browser, width: f64) -> SpaceLayout {
        layout_strip(b.active_space(), b.essentials(), width, 20.0, None)
    }

    fn rect(l: &SpaceLayout, id: TabId) -> Rect {
        l.rect_of(SidebarItem::Tab(id)).unwrap()
    }

    #[test]
    fn tabs_run_left_to_right_in_one_row() {
        let (b, ids) = browser(1, 3);
        let l = strip(&b, 1000.0);
        let rects: Vec<Rect> = ids.iter().map(|id| rect(&l, *id)).collect();
        assert!(rects.windows(2).all(|w| w[0].max_x() < w[1].x));
        assert!(rects.iter().all(|r| (r.y - rects[0].y).abs() < 1e-9));
        assert!(
            (rects[0].center().1 - 20.0).abs() < 1e-9,
            "centred on the row"
        );
        // Pinned tabs stand a little apart from yours.
        assert!(rects[1].x - rects[0].max_x() > rects[2].x - rects[1].max_x());
        let plus = l.rect_of(SidebarItem::NewTab).unwrap();
        assert!(plus.x > rects[3].max_x(), "new tab follows your tabs");
        assert_eq!(l.rect_of(SidebarItem::Header(Section::Tabs)), None);
        assert!(l.is_across());
    }

    #[test]
    fn tabs_share_the_row_between_their_limits() {
        let (b, ids) = browser(0, 2);
        let roomy = strip(&b, 1400.0);
        assert!((rect(&roomy, ids[0]).width - STRIP_TAB_MAX).abs() < 1e-9);
        let (b, ids) = browser(0, 8);
        let l = strip(&b, 1000.0);
        let w = rect(&l, ids[0]).width;
        assert!(w > STRIP_TAB_MIN && w < STRIP_TAB_MAX);
        let plus = l.rect_of(SidebarItem::NewTab).unwrap();
        assert!(plus.max_x() <= 1000.0, "they shrink to fit");
        let (b, ids) = browser(0, 40);
        let crowded = strip(&b, 1000.0);
        assert!((rect(&crowded, ids[0]).width - STRIP_TAB_MIN).abs() < 1e-9);
    }

    #[test]
    fn closing_tabs_keeps_the_next_close_button_under_the_pointer() {
        let (mut b, ids) = browser(0, 9);
        let lay =
            |b: &Browser, held| layout_strip(b.active_space(), b.essentials(), 1200.0, 20.0, held);
        let was = rect(&lay(&b, None), ids[3]);
        b.close(ids[3]).unwrap();
        assert_eq!(rect(&lay(&b, Some(was.width)), ids[4]), was);
        assert!(
            rect(&lay(&b, None), ids[4]).width > was.width,
            "then they grow"
        );
    }

    #[test]
    fn a_tab_pins_in_the_strip_when_nothing_is_pinned() {
        let (b, ids) = browser(0, 3);
        let l = strip(&b, 1000.0);
        let d = l.drop_target(-40.0, 20.0, false, b.position(ids[1]));
        assert_eq!(d.map(|d| d.section), Some(Section::Pinned));
    }

    #[test]
    fn a_folder_header_hugs_its_name() {
        assert!((folder_width("A") - STRIP_FOLDER_MIN).abs() < 1e-9);
        assert!(folder_width("Reading") < folder_width("Reading list"));
        assert!((folder_width(&"long ".repeat(20)) - STRIP_FOLDER_MAX).abs() < 1e-9);
    }

    #[test]
    fn essentials_lead_the_row_as_square_tiles() {
        let (mut b, ids) = browser(0, 2);
        b.toggle_essential(ids[0]).unwrap();
        let l = strip(&b, 1000.0);
        let tile = l.rect_of(SidebarItem::Essential(ids[0])).unwrap();
        assert!((tile.width - tile.height).abs() < 1e-9);
        assert!(tile.max_x() < rect(&l, ids[1]).x);
        let grid = l.grid.as_ref().unwrap();
        assert!(grid.takes_drop(tile.center().0, tile.center().1));
    }

    #[test]
    fn a_dragged_tab_aims_along_the_row() {
        let (b, ids) = browser(0, 3);
        let l = strip(&b, 1000.0);
        let (r0, r2) = (rect(&l, ids[0]), rect(&l, ids[2]));
        let from = b.position(ids[0]);
        // Dragging the first tab past the last moves it to the end.
        let d = l
            .drop_target(r2.max_x(), r2.center().1, false, from)
            .unwrap();
        assert_eq!((d.section, d.index), (Section::Tabs, 2));
        // The line stands upright between tabs.
        assert!(d.line.height > d.line.width);
        assert!((d.line.y - r0.y).abs() < 1e-9);
        // Back where it started is no move.
        assert_eq!(
            l.drop_target(r0.center().0, r0.center().1, false, from),
            None
        );
    }

    #[test]
    fn agent_tabs_follow_yours_after_a_hairline() {
        let (mut b, ids) = browser(0, 1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        let l = strip(&b, 1200.0);
        let zone = l.agents.unwrap();
        let row = rect(&l, agent);
        assert!(rect(&l, ids[0]).max_x() < zone.x);
        assert!(
            (row.x - (zone.x + AGENT_RULE_BAND)).abs() < 1e-9,
            "after the hairline band"
        );
        assert!(
            (row.width - rect(&l, ids[0]).width).abs() < 1e-9,
            "a full tab, like yours"
        );
        // An agent tab lands only among agents, yours only outside them.
        let d = l
            .drop_target(row.max_x(), row.center().1, true, b.position(agent))
            .map(|d| d.section);
        assert!(d.is_none() || d == Some(Section::Agents));
        let mine = l.drop_target(row.max_x(), row.center().1, false, b.position(ids[0]));
        assert!(mine.is_none_or(|d| d.section != Section::Agents));
    }

    #[test]
    fn a_click_on_a_tabs_right_end_closes_it() {
        let (b, ids) = browser(0, 2);
        let l = strip(&b, 1000.0);
        let r = rect(&l, ids[1]);
        let y = r.center().1;
        assert_eq!(l.hit(r.max_x() - 4.0, y), Some(SidebarHit::Close(ids[1])));
        assert_eq!(
            l.hit(r.x + 4.0, y),
            Some(SidebarHit::Item(SidebarItem::Tab(ids[1])))
        );
    }

    #[test]
    fn pinned_tabs_are_icons_with_no_close() {
        let (b, ids) = browser(2, 1);
        let l = strip(&b, 1000.0);
        let pin = rect(&l, ids[0]);
        assert!((pin.width - STRIP_ICON).abs() < 1e-9);
        assert_eq!(
            l.hit(pin.max_x() - 2.0, pin.center().1),
            Some(SidebarHit::Item(SidebarItem::Tab(ids[0])))
        );
        assert!(rect(&l, ids[2]).width > STRIP_TAB_MIN);
    }

    #[test]
    fn agent_tabs_keep_the_rows_right_end() {
        let (mut b, ids) = browser(0, 1);
        let agent = b.open_agent_tab("claude", "https://a.test/", "");
        let l = strip(&b, 1400.0);
        let tray = l.agents.unwrap();
        assert!((tray.max_x() - 1400.0).abs() < 1e-9);
        let plus = l.rect_of(SidebarItem::NewTab).unwrap();
        assert!(
            plus.max_x() < tray.x - 100.0,
            "room between your tabs and the agents"
        );
        assert!(rect(&l, agent).x > tray.x);
        // Dropping an agent tab at the end still lands among agents.
        let row = rect(&l, agent);
        let d = l.drop_target(row.max_x() + 2.0, row.center().1, true, None);
        assert_eq!(d.map(|d| d.section), Some(Section::Agents));
        assert!(rect(&l, ids[0]).max_x() < plus.x);
    }

    #[test]
    fn spaces_slide_side_by_side_in_the_tab_row() {
        let tabs = Rect::new(90.0, 0.0, 1000.0, 40.0);
        assert!(strip_page_frame(1, 1, tabs, 0.0).x.abs() < 1e-9);
        assert!((strip_page_frame(2, 1, tabs, 0.0).x - 1000.0).abs() < 1e-9);
        assert!((strip_page_frame(0, 1, tabs, 0.0).height - 40.0).abs() < 1e-9);
    }

    #[test]
    fn folders_in_the_tab_list_lead_their_tabs_in_the_row() {
        let (mut b, ids) = browser(0, 3);
        let f = b
            .new_folder(&ids[1..], Section::Tabs, None)
            .unwrap()
            .unwrap();
        let l = strip(&b, 1200.0);
        let head = l.rect_of(SidebarItem::Folder(f)).unwrap();
        assert!(rect(&l, ids[0]).max_x() < head.x);
        assert!(head.max_x() < rect(&l, ids[1]).x);
        assert!(rect(&l, ids[1]).width > STRIP_ICON, "tabs, not icons");
        let d = l.drop_target(head.center().0, 20.0, false, Some((Section::Tabs, 0)));
        assert_eq!(d.map(|d| d.folder), Some(Some(f)));
        b.toggle_folder(f);
        b.activate(ids[0]).unwrap();
        let l = strip(&b, 1200.0);
        assert_eq!(l.rect_of(SidebarItem::Tab(ids[2])), None, "folded away");
    }
}
