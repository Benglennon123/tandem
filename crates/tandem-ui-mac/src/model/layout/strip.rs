//! Geometry of the tab strip: the sidebar laid across the top of the window,
//! for the `Top` sidebar setting.
//!
//! The strip has two rows, each with one job.
//!
//! - The tab row is where you are and what is open: the traffic lights, the
//!   space button, then the space's tabs. Essentials are square tiles, pinned
//!   tabs are icons, your tabs share the room left and end in a "+". Agent
//!   tabs keep the row's right end, after an upright hairline, so agents stay
//!   in view however many tabs you have.
//! - The toolbar row is what you do with the page: the sidebar toggle, back,
//!   forward and reload, the address bar, then downloads and settings.
//!
//! The space button names the space. A space is its own profile, so it needs
//! no second name. Its menu switches spaces, makes one and renames the space,
//! so the sidebar's space dots, "+" and space name have no place here.
//!
//! A space's tabs lay out as a [`SpaceLayout`], as in the sidebar, so rows,
//! hits, drags and fills work the same way. Only the axis turns: drop gaps aim
//! and draw along `x`.

use tandem_core::TabId;

use super::agents::AGENT_RULE_BAND;
use super::essentials::{ESSENTIAL_GAP, EssentialsGrid};
use super::page::{Gap, SpaceLayout, foldered};
use super::{
    ADDRESS_HEIGHT, COPY_SIZE, GROUP_GAP, ROW_GAP, Rect, SIDEBAR_PAD, SidebarChrome, SidebarItem,
    TOOL_GAP, TOOL_SIZE, TRAFFIC_LIGHT_ZONE, ToolbarButton,
};
use crate::model::browser::{Section, SectionEntry, Space};
use crate::tokens::space;

/// `strip-height`: the tab row, the address row and a gap under it.
pub const STRIP_HEIGHT: f64 = TRAFFIC_LIGHT_ZONE + ADDRESS_HEIGHT + space::S8;
/// `strip-tab`: height of a tab in the strip, and the side of an Essentials tile.
pub const STRIP_TAB_HEIGHT: f64 = 32.0;
/// `strip-tab-min`: the narrowest a tab gets before the row runs out of room.
pub const STRIP_TAB_MIN: f64 = 96.0;
/// `strip-tab-max`: the widest a tab gets when there is room to spare.
pub const STRIP_TAB_MAX: f64 = 220.0;
/// `strip-folder`: width of a folder header among the pinned icons.
pub const STRIP_GROUP_WIDTH: f64 = 104.0;
/// `strip-icon`: a pinned tab or the new tab button, the row favicon with 8 pt
/// either side.
pub const STRIP_ICON: f64 = 34.0;
/// `strip-space-max`: the widest the space button gets. Longer names truncate.
pub const STRIP_SPACE_MAX: f64 = 200.0;
/// Room between the space button and the tabs, and between pinned tabs and yours.
const PART: f64 = space::S12;
/// How far the aim of a gap at a folder's end moves into the tab beside it, so
/// "last in the folder" and "just after the folder" both stay reachable.
const NUDGE: f64 = STRIP_ICON / 4.0;

/// Where the strip's fixed parts sit, in strip coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct StripBar {
    /// Toolbar buttons, address bar and copy button, on the toolbar row.
    pub chrome: SidebarChrome,
    /// The space button, at the start of the tab row.
    pub space: Rect,
    /// The rest of the tab row, after the space button. Space pages go here.
    pub tabs: Rect,
    /// Vertical centre of the tabs, in the tab row's coordinates.
    pub center: f64,
    /// The downloads button, while there are downloads to list.
    pub downloads: Option<Rect>,
    /// Room for the web panel icons, before downloads and settings, while there
    /// are panels.
    pub panels: Option<Rect>,
    /// The settings button, at the toolbar row's right end.
    pub settings: Rect,
}

/// Lays out the strip's fixed parts for a window `width` wide. `lights` is the
/// traffic lights' right edge and vertical centre, `None` when they are hidden
/// for good, as in fullscreen. `space` is how wide the space button's words
/// are. `downloads` says whether the downloads button shows, and `panels` how
/// wide the web panel icons are, zero for none.
#[must_use]
pub fn strip_bar(
    width: f64,
    lights: Option<(f64, f64)>,
    space: f64,
    downloads: bool,
    panels: f64,
) -> StripBar {
    let half = STRIP_TAB_HEIGHT / 2.0;
    let edge = (TRAFFIC_LIGHT_ZONE - STRIP_TAB_HEIGHT) / 4.0;
    let center = lights
        .map_or(TRAFFIC_LIGHT_ZONE / 2.0, |(_, cy)| cy)
        .clamp(half + edge, TRAFFIC_LIGHT_ZONE - half - edge);
    let top = (center - half).round();

    // The tab row: the space button, then the space's tabs.
    let lead = lights.map_or(SIDEBAR_PAD, |(right, _)| right + space::S12);
    let button_width = (space + 2.0 * space::S12).min(STRIP_SPACE_MAX);
    let space_button = Rect::new(lead, top, button_width, STRIP_TAB_HEIGHT);
    let tabs_x = space_button.max_x() + PART;
    let tabs = Rect::new(
        tabs_x,
        0.0,
        (width - tabs_x - SIDEBAR_PAD).max(0.0),
        TRAFFIC_LIGHT_ZONE,
    );

    // The toolbar row: buttons, the address bar, then downloads and settings.
    let mid = TRAFFIC_LIGHT_ZONE + ADDRESS_HEIGHT / 2.0;
    let tool = |x: f64| Rect::new(x, mid - TOOL_SIZE / 2.0, TOOL_SIZE, TOOL_SIZE);
    let mut tools = Vec::with_capacity(ToolbarButton::ALL.len());
    let mut x = SIDEBAR_PAD - 2.0;
    for button in ToolbarButton::ALL {
        tools.push((button, tool(x)));
        x += TOOL_SIZE + TOOL_GAP;
    }
    let settings = tool(width - SIDEBAR_PAD + 2.0 - TOOL_SIZE);
    let downloads = downloads.then(|| tool(settings.x - TOOL_GAP - TOOL_SIZE));
    let address_x = x - TOOL_GAP + space::S8;
    let end = downloads.map_or(settings.x, |d| d.x);
    let panels = (panels > 0.0).then(|| {
        Rect::new(
            end - TOOL_GAP - panels,
            TRAFFIC_LIGHT_ZONE,
            panels,
            ADDRESS_HEIGHT,
        )
    });
    let address_end = panels.map_or(end, |p| p.x) - space::S8;
    let address = Rect::new(
        address_x,
        TRAFFIC_LIGHT_ZONE,
        (address_end - address_x).max(0.0),
        ADDRESS_HEIGHT,
    );
    let inset = (ADDRESS_HEIGHT - COPY_SIZE) / 2.0;
    let copy = Rect::new(
        address.max_x() - inset - COPY_SIZE,
        address.y + inset,
        COPY_SIZE,
        COPY_SIZE,
    );
    StripBar {
        chrome: SidebarChrome {
            tools,
            address,
            copy,
        },
        space: space_button,
        tabs,
        center,
        downloads,
        panels,
        settings,
    }
}

/// Frame of space `index` in the tab row, when `active` is shown, with a swipe
/// of `drag` points under way. Spaces sit side by side, as in the sidebar.
#[must_use]
pub fn strip_page_frame(index: usize, active: usize, tabs: Rect, drag: f64) -> Rect {
    #[allow(clippy::cast_precision_loss)]
    let slot = index as f64 - active as f64;
    Rect::new(slot * tabs.width + drag, 0.0, tabs.width, tabs.height)
}

/// Lays out one space's tabs across a tab row `width` wide, centred on
/// `center`: the Essentials it shows, pinned tabs as icons and their folders,
/// your tabs, the new tab button, then the agent tabs at the row's right end.
/// Your tabs and agents' share the room left, between
/// `STRIP_TAB_MIN` and `STRIP_TAB_MAX` wide each.
#[must_use]
pub fn layout_strip(page: &Space, essentials: &[TabId], width: f64, center: f64) -> SpaceLayout {
    let top = (center - STRIP_TAB_HEIGHT / 2.0).round();
    // Place once with no room for tabs, to learn what the rest takes.
    let fixed = Placer::new(top, 0.0).run(page, essentials);
    let tab = if fixed.flex == 0 {
        STRIP_TAB_MAX
    } else {
        #[allow(clippy::cast_precision_loss)]
        let share = (width - fixed.x) / fixed.flex as f64;
        share.clamp(STRIP_TAB_MIN, STRIP_TAB_MAX).floor()
    };
    let mut placed = Placer::new(top, tab).run(page, essentials);
    placed.agents_to_the_end(width);
    let (fixed, fixed_gaps) = (placed.items.len(), placed.gaps.len());
    SpaceLayout {
        splits: super::split_group::shown(page, &placed.items),
        items: placed.items,
        height: TRAFFIC_LIGHT_ZONE,
        // The strip never scrolls, and every point is in its row.
        list_top: f64::NEG_INFINITY,
        scroll: 0.0,
        fixed,
        fixed_gaps,
        clear: None,
        grid: placed.grid,
        agents: placed.agents,
        gaps: placed.gaps,
        foldered: foldered(page),
        inner: width,
        cross: Some((top, STRIP_TAB_HEIGHT)),
    }
}

/// Walks a space left to right, placing items `tab` wide.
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
    /// Where the agent tabs' items and gaps start.
    agents_from: (usize, usize),
}

impl Placer {
    fn new(top: f64, tab: f64) -> Self {
        Self {
            top,
            tab,
            x: 0.0,
            flex: 0,
            items: Vec::new(),
            gaps: Vec::new(),
            grid: None,
            agents: None,
            agents_from: (0, 0),
        }
    }

    fn run(mut self, page: &Space, essentials: &[TabId]) -> Self {
        self.tiles(essentials);
        self.listed(page, Section::Pinned);
        self.listed(page, Section::Tabs);
        self.push(SidebarItem::NewTab, STRIP_ICON);
        let agents = page.section(Section::Agents);
        if agents.iter().any(|t| page.rows_at(*t) != [None, None]) {
            self.agent_tabs(page, agents);
        }
        self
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
        if !pinned && entries.is_empty() {
            let before = self.before();
            self.gaps.push(gap(0, None, before, before, true));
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
            let head = self.push(SidebarItem::Folder(folder), STRIP_GROUP_WIDTH);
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

    /// Moves the agent tabs to the row's right end, when there is room, so
    /// agents keep their place however many tabs you open.
    fn agents_to_the_end(&mut self, width: f64) {
        let Some(zone) = self.agents else { return };
        let shift = (width - zone.max_x()).max(0.0);
        let (items, gaps) = self.agents_from;
        for (_, rect) in &mut self.items[items..] {
            *rect = rect.offset(shift, 0.0);
        }
        for gap in &mut self.gaps[gaps..] {
            gap.aim += shift;
            gap.line += shift;
        }
        self.agents = Some(zone.offset(shift, 0.0));
    }

    /// The agent tabs, after an upright hairline in a band of their own. Each
    /// shows its title over the agent's status line, as in the sidebar.
    fn agent_tabs(&mut self, page: &Space, tabs: &[TabId]) {
        self.x += GROUP_GAP - ROW_GAP;
        self.agents_from = (self.items.len(), self.gaps.len());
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
        layout_strip(b.active_space(), b.essentials(), width, 20.0)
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
        assert_eq!(
            l.hit(r.max_x() - 4.0, y),
            Some(super::super::SidebarHit::Close(ids[1]))
        );
        assert_eq!(
            l.hit(r.x + 4.0, y),
            Some(super::super::SidebarHit::Item(SidebarItem::Tab(ids[1])))
        );
    }

    #[test]
    fn the_space_button_leads_the_tab_row_after_the_lights() {
        let bar = strip_bar(1200.0, Some((78.0, 18.0)), 60.0, false, 0.0);
        assert!(bar.space.x > 78.0);
        assert!(bar.space.max_x() < bar.tabs.x, "the tabs follow it");
        assert!((bar.space.center().1 - 18.0).abs() < 1e-9);
        assert!((bar.tabs.max_x() - (1200.0 - SIDEBAR_PAD)).abs() < 1e-9);
        // A long name stops growing the button.
        let long = strip_bar(1200.0, Some((78.0, 18.0)), 900.0, false, 0.0);
        assert!((long.space.width - STRIP_SPACE_MAX).abs() < 1e-9);
        // Fullscreen: no lights, so the button starts at the edge.
        let full = strip_bar(1200.0, None, 60.0, false, 0.0);
        assert!((full.space.x - SIDEBAR_PAD).abs() < 1e-9);
    }

    #[test]
    fn the_toolbar_row_ends_in_downloads_and_settings() {
        let bar = strip_bar(1200.0, Some((78.0, 18.0)), 60.0, false, 0.0);
        let a = bar.chrome.address;
        assert!(a.y >= bar.tabs.max_y() && a.max_y() < STRIP_HEIGHT);
        let reload = bar.chrome.tool(ToolbarButton::Reload).unwrap();
        assert!(reload.max_x() < a.x);
        assert!(bar.chrome.tool(ToolbarButton::Sidebar).is_some());
        assert_eq!(bar.downloads, None, "no downloads, no button");
        assert!(a.max_x() < bar.settings.x);
        assert!((bar.settings.center().1 - a.center().1).abs() < 1e-9);
        let busy = strip_bar(1200.0, Some((78.0, 18.0)), 60.0, true, 0.0);
        let d = busy.downloads.unwrap();
        assert!(busy.chrome.address.max_x() < d.x && d.max_x() < busy.settings.x);
        assert!(
            busy.chrome.address.width < a.width,
            "the address bar makes room"
        );
        assert_eq!(
            bar.chrome.hit(a.x + 10.0, a.center().1),
            Some(super::super::ChromeHit::Address)
        );
    }

    #[test]
    fn web_panel_icons_take_room_from_the_address_bar() {
        let plain = strip_bar(1200.0, Some((78.0, 18.0)), 60.0, true, 0.0);
        assert_eq!(plain.panels, None);
        let with = strip_bar(1200.0, Some((78.0, 18.0)), 60.0, true, 90.0);
        let room = with.panels.expect("room");
        let downloads = with.downloads.expect("downloads");
        assert_eq!(room.max_x() + TOOL_GAP, downloads.x);
        assert_eq!(room.width, 90.0);
        assert!(with.chrome.address.max_x() < room.x);
        assert_eq!(
            plain.chrome.address.width - with.chrome.address.width,
            90.0 + TOOL_GAP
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
            Some(super::super::SidebarHit::Item(SidebarItem::Tab(ids[0])))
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
