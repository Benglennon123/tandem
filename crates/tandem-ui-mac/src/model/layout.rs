//! Chrome geometry. Pure functions from model state to rectangles.
//!
//! All rectangles use a top-left origin with y growing down, in points. The
//! AppKit views are flipped to match, so these numbers go straight into frames.
//! Hit testing and drag targets use the same rectangles, so what is drawn and
//! what is clickable never drift apart.

use tandem_core::TabId;

use super::browser::{Section, Space};
use super::sidebar::Sidebar;
use crate::tokens::{radius, space};

/// Height of the toolbar row that shares the top of the sidebar with the traffic lights.
pub const TRAFFIC_LIGHT_ZONE: f64 = 40.0;
/// Height of the address bar under the toolbar.
pub const ADDRESS_HEIGHT: f64 = 34.0;
/// Corner radius of the address bar.
pub const ADDRESS_RADIUS: f64 = radius::CONTROL;
/// Top of a space's page content: below the toolbar, address bar and a gap.
pub const SPACE_TOP: f64 = TRAFFIC_LIGHT_ZONE + ADDRESS_HEIGHT + space::S12;
/// Size of a toolbar button.
pub const TOOL_SIZE: f64 = 28.0;
/// Gap between toolbar buttons.
pub const TOOL_GAP: f64 = 2.0;
/// Vertical centre of the toolbar when the traffic lights are hidden.
pub const TOOL_CENTER: f64 = 18.0;
/// Horizontal padding inside the sidebar.
pub const SIDEBAR_PAD: f64 = space::S8;
/// Height of the space name above the tabs.
pub const HEADER_HEIGHT: f64 = 20.0;
/// Height of a group header: Pinned, Tabs, Agents.
pub const GROUP_HEIGHT: f64 = 26.0;
/// Gap after each group.
pub const GROUP_GAP: f64 = space::S8;
/// Height of a tab row.
pub const ROW_HEIGHT: f64 = 32.0;
/// Gap between tab rows.
pub const ROW_GAP: f64 = space::S4;
/// Width of the close target at the right end of a tab row.
pub const CLOSE_SIZE: f64 = 26.0;
/// Height of the space switcher at the bottom of the sidebar.
pub const BOTTOM_BAR_HEIGHT: f64 = 40.0;
/// Size of one space dot's click target.
pub const DOT_TARGET: f64 = 20.0;
/// Gap between space dot targets.
pub const DOT_GAP: f64 = space::S4;
/// Inset around page content when the sidebar is expanded.
pub const CONTENT_INSET: f64 = space::S8;
/// Corner radius of the page sheet when inset.
pub const CONTENT_RADIUS: f64 = radius::SHEET;
/// Inset of the peeking sidebar from the window edges.
pub const PEEK_INSET: f64 = space::S8;
/// Top of the page sheet in compact mode: a slim bar of paper that keeps the
/// traffic lights clear of the page.
pub const COMPACT_BAR: f64 = TRAFFIC_LIGHT_ZONE;
/// Corner radius of the peeking sidebar.
pub const PEEK_RADIUS: f64 = radius::SHEET;
/// Widest command bar.
pub const COMMAND_WIDTH: f64 = 640.0;
/// Height of the command bar's input line.
pub const COMMAND_INPUT_HEIGHT: f64 = space::S48;
/// Height of one command bar result.
pub const COMMAND_ROW_HEIGHT: f64 = 44.0;
/// Padding above and below the command bar results.
pub const COMMAND_LIST_PAD: f64 = space::S8;

/// A rectangle with a top-left origin.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Rect {
    /// Creates a rectangle.
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Right edge.
    #[must_use]
    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }

    /// Bottom edge.
    #[must_use]
    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }

    /// Centre point.
    #[must_use]
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    /// True if the point lies inside.
    #[must_use]
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && x < self.max_x() && y >= self.y && y < self.max_y()
    }

    /// The same rectangle moved by `dx`, `dy`.
    #[must_use]
    pub fn offset(&self, dx: f64, dy: f64) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }
}

/// Where the window's big pieces go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChromeLayout {
    /// Sidebar frame. Off screen to the left when hidden.
    pub sidebar: Rect,
    /// Sidebar corner radius. Zero when it sits flush with the window.
    pub sidebar_radius: f64,
    /// True when the sidebar floats over content and casts a shadow.
    pub sidebar_floats: bool,
    /// Page content frame.
    pub content: Rect,
    /// Page content corner radius.
    pub content_radius: f64,
    /// True when content is inset and casts a shadow.
    pub content_inset: bool,
    /// True when the window's traffic lights should show.
    pub traffic_lights: bool,
}

/// Lays out the window for a size and sidebar state.
///
/// The traffic lights always show, except in native fullscreen where macOS
/// hides them. In compact mode the page sheet starts below a slim bar so the
/// lights never sit on the page. Fullscreen drops the bar.
#[must_use]
pub fn chrome_layout(width: f64, height: f64, sidebar: &Sidebar, fullscreen: bool) -> ChromeLayout {
    let w = sidebar.width();
    if !sidebar.is_compact() {
        return ChromeLayout {
            sidebar: Rect::new(0.0, 0.0, w, height),
            sidebar_radius: 0.0,
            sidebar_floats: false,
            content: Rect::new(
                w,
                CONTENT_INSET,
                (width - w - CONTENT_INSET).max(0.0),
                (height - 2.0 * CONTENT_INSET).max(0.0),
            ),
            content_radius: CONTENT_RADIUS,
            content_inset: true,
            traffic_lights: !fullscreen,
        };
    }
    let peek_height = (height - 2.0 * PEEK_INSET).max(0.0);
    let x = if sidebar.is_peeking() {
        PEEK_INSET
    } else {
        // Far enough left that the shadow is gone too.
        -w - 3.0 * PEEK_INSET
    };
    ChromeLayout {
        sidebar: Rect::new(x, PEEK_INSET, w, peek_height),
        sidebar_radius: PEEK_RADIUS,
        sidebar_floats: true,
        content: if fullscreen {
            Rect::new(0.0, 0.0, width, height)
        } else {
            Rect::new(
                CONTENT_INSET,
                COMPACT_BAR,
                (width - 2.0 * CONTENT_INSET).max(0.0),
                (height - COMPACT_BAR - CONTENT_INSET).max(0.0),
            )
        },
        content_radius: if fullscreen { 0.0 } else { CONTENT_RADIUS },
        content_inset: !fullscreen,
        traffic_lights: !fullscreen,
    }
}

/// A button in the sidebar's toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolbarButton {
    /// Switch between the full sidebar and compact mode.
    Sidebar,
    /// Go back.
    Back,
    /// Go forward.
    Forward,
    /// Reload, or stop while the page loads.
    Reload,
}

impl ToolbarButton {
    /// Every button, left to right.
    pub const ALL: [Self; 4] = [Self::Sidebar, Self::Back, Self::Forward, Self::Reload];
}

/// What a point in the sidebar's fixed top area lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeHit {
    /// A toolbar button.
    Tool(ToolbarButton),
    /// The address bar.
    Address,
}

/// Geometry of the sidebar's fixed top area: toolbar and address bar.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarChrome {
    /// Toolbar buttons that fit, left to right.
    pub tools: Vec<(ToolbarButton, Rect)>,
    /// The address bar.
    pub address: Rect,
}

/// Lays out the toolbar and address bar for a sidebar width.
///
/// `lights` is the right edge and vertical centre of the traffic lights in
/// sidebar coordinates, when they show. Navigation buttons sit at the right,
/// lined up with the lights. The sidebar button follows the lights when there
/// is room for it.
#[must_use]
pub fn sidebar_chrome(width: f64, lights: Option<(f64, f64)>) -> SidebarChrome {
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let (left, center) = lights.map_or((SIDEBAR_PAD - 2.0, TOOL_CENTER), |(right, cy)| {
        (right + 8.0, cy)
    });
    let center = center.max(TOOL_SIZE / 2.0);
    let y = center - TOOL_SIZE / 2.0;
    let nav = [
        ToolbarButton::Back,
        ToolbarButton::Forward,
        ToolbarButton::Reload,
    ];
    #[allow(clippy::cast_precision_loss)]
    let nav_width = nav.len() as f64 * (TOOL_SIZE + TOOL_GAP) - TOOL_GAP;
    let nav_x = width - SIDEBAR_PAD + 2.0 - nav_width;
    let mut tools = Vec::with_capacity(ToolbarButton::ALL.len());
    if left + TOOL_SIZE + 6.0 <= nav_x {
        tools.push((
            ToolbarButton::Sidebar,
            Rect::new(left, y, TOOL_SIZE, TOOL_SIZE),
        ));
    }
    for (i, button) in nav.into_iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let x = nav_x + i as f64 * (TOOL_SIZE + TOOL_GAP);
        tools.push((button, Rect::new(x, y, TOOL_SIZE, TOOL_SIZE)));
    }
    SidebarChrome {
        tools,
        address: Rect::new(SIDEBAR_PAD, TRAFFIC_LIGHT_ZONE, inner, ADDRESS_HEIGHT),
    }
}

impl SidebarChrome {
    /// Frame of a toolbar button, if it fits.
    #[must_use]
    pub fn tool(&self, button: ToolbarButton) -> Option<Rect> {
        self.tools
            .iter()
            .find(|(b, _)| *b == button)
            .map(|(_, r)| *r)
    }

    /// What lies under a point.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Option<ChromeHit> {
        if self.address.contains(x, y) {
            return Some(ChromeHit::Address);
        }
        self.tools
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(b, _)| ChromeHit::Tool(*b))
    }
}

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
}

/// A place a dragged tab can land: a section, an index in it, and the
/// vertical centre of the target on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Slot {
    section: Section,
    index: usize,
    y: f64,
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
    slots: Vec<Slot>,
}

/// Lays out one space's page for a sidebar width: the space name, the new
/// tab row, then each group's header and, unless folded, its tabs.
#[must_use]
pub fn layout_space(space: &Space, width: f64) -> SpaceLayout {
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let mut y = SPACE_TOP;
    let header = Rect::new(SIDEBAR_PAD + 6.0, y, inner - 6.0, HEADER_HEIGHT);
    y += HEADER_HEIGHT + 4.0;

    let mut items = Vec::with_capacity(space.len() + 4);
    let mut slots = Vec::with_capacity(space.len() + 3);
    items.push((
        SidebarItem::NewTab,
        Rect::new(SIDEBAR_PAD, y, inner, ROW_HEIGHT),
    ));
    y += ROW_HEIGHT + GROUP_GAP;

    for section in Section::ALL {
        let tabs = space.section(section);
        // The agent group appears once an agent opens a tab.
        if section == Section::Agents && tabs.is_empty() {
            continue;
        }
        let collapsed = space.is_collapsed(section);
        let head = Rect::new(SIDEBAR_PAD, y, inner, GROUP_HEIGHT);
        items.push((SidebarItem::Header(section), head));
        slots.push(Slot {
            section,
            index: if collapsed { tabs.len() } else { 0 },
            y: head.center().1,
        });
        y += GROUP_HEIGHT + 2.0;
        if !collapsed {
            for (index, id) in tabs.iter().enumerate() {
                let row = Rect::new(SIDEBAR_PAD, y, inner, ROW_HEIGHT);
                items.push((SidebarItem::Tab(*id), row));
                slots.push(Slot {
                    section,
                    index,
                    y: row.center().1,
                });
                y += ROW_HEIGHT + ROW_GAP;
            }
        }
        y += GROUP_GAP;
    }
    SpaceLayout {
        header,
        items,
        height: y,
        slots,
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
        let (item, rect) = self.items.iter().find(|(_, r)| r.contains(x, y))?;
        match item {
            SidebarItem::Tab(id) if x >= rect.max_x() - CLOSE_SIZE => Some(SidebarHit::Close(*id)),
            other => Some(SidebarHit::Item(*other)),
        }
    }

    /// Where a dragged tab would land: the section and index of the slot
    /// nearest the pointer. Group headers are slots too, so a tab can be
    /// dropped into an empty or folded group. Agent tabs land only in the
    /// agent group, and the human's tabs only outside it.
    #[must_use]
    pub fn drop_target(&self, y: f64, agent: bool) -> Option<(Section, usize)> {
        self.slots
            .iter()
            .filter(|s| (s.section == Section::Agents) == agent)
            .min_by(|a, b| (a.y - y).abs().total_cmp(&(b.y - y).abs()))
            .map(|s| (s.section, s.index))
    }
}

/// Click targets of the space dots, at the right of the sidebar's bottom bar.
#[must_use]
pub fn space_dots(width: f64, height: f64, count: usize) -> Vec<Rect> {
    #[allow(clippy::cast_precision_loss)]
    let n = count as f64;
    let total = n * DOT_TARGET + (n - 1.0).max(0.0) * DOT_GAP;
    let x0 = width - SIDEBAR_PAD - total;
    let y = height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - DOT_TARGET) / 2.0;
    (0..count)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let i = i as f64;
            Rect::new(x0 + i * (DOT_TARGET + DOT_GAP), y, DOT_TARGET, DOT_TARGET)
        })
        .collect()
}

/// Frame of the brand mark and wordmark at the left of the sidebar's bottom bar.
#[must_use]
pub fn brand_frame(height: f64) -> Rect {
    let h = 20.0;
    Rect::new(
        SIDEBAR_PAD + 6.0,
        height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - h) / 2.0,
        90.0,
        h,
    )
}

/// Frame of a space's page. Pages sit side by side, the active one at x = 0.
/// `drag` shifts all pages while a swipe is in progress.
#[must_use]
pub fn page_frame(index: usize, active: usize, width: f64, height: f64, drag: f64) -> Rect {
    #[allow(clippy::cast_precision_loss)]
    let slot = index as f64 - active as f64;
    Rect::new(
        slot * width + drag,
        0.0,
        width,
        (height - BOTTOM_BAR_HEIGHT).max(0.0),
    )
}

/// Frame of the command bar over the content, for a number of result rows.
#[must_use]
pub fn command_bar_frame(content: Rect, rows: usize) -> Rect {
    let width = COMMAND_WIDTH.min(content.width - 48.0).max(280.0);
    #[allow(clippy::cast_precision_loss)]
    let list = if rows == 0 {
        0.0
    } else {
        rows as f64 * COMMAND_ROW_HEIGHT + 2.0 * COMMAND_LIST_PAD + 1.0
    };
    Rect::new(
        content.x + (content.width - width) / 2.0,
        content.y + (content.height * 0.18).max(48.0),
        width,
        COMMAND_INPUT_HEIGHT + list,
    )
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

    #[test]
    fn expanded_puts_content_beside_the_sidebar() {
        let l = chrome_layout(1200.0, 800.0, &Sidebar::default(), false);
        assert_eq!(l.sidebar, Rect::new(0.0, 0.0, 240.0, 800.0));
        assert_eq!(l.content, Rect::new(240.0, 8.0, 952.0, 784.0));
        assert!(l.content_inset && l.traffic_lights && !l.sidebar_floats);
    }

    #[test]
    fn compact_hides_the_sidebar_and_keeps_the_traffic_lights() {
        let mut s = Sidebar::default();
        s.toggle_compact();
        let l = chrome_layout(1200.0, 800.0, &s, false);
        // The sheet starts below the bar the traffic lights live in.
        assert_eq!(
            l.content,
            Rect::new(8.0, COMPACT_BAR, 1184.0, 800.0 - COMPACT_BAR - 8.0)
        );
        assert!(l.sidebar.max_x() < 0.0);
        assert!(l.traffic_lights && l.content_inset);
        s.set_peeking(true);
        let l = chrome_layout(1200.0, 800.0, &s, false);
        assert_eq!(l.sidebar.x, PEEK_INSET);
        assert!(l.sidebar_floats && l.traffic_lights);
        // Peeking floats over the page. The page does not move.
        assert_eq!(l.content.y, COMPACT_BAR);
    }

    #[test]
    fn fullscreen_drops_the_traffic_lights_and_the_compact_bar() {
        let mut s = Sidebar::default();
        let l = chrome_layout(1200.0, 800.0, &s, true);
        assert!(!l.traffic_lights);
        s.toggle_compact();
        let l = chrome_layout(1200.0, 800.0, &s, true);
        assert_eq!(l.content, Rect::new(0.0, 0.0, 1200.0, 800.0));
        assert!(!l.traffic_lights && !l.content_inset);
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
        assert_eq!(l.drop_target(0.0, true), Some((Section::Agents, 0)));
        assert_eq!(
            l.drop_target(row.center().1, false).map(|t| t.0),
            Some(Section::Tabs)
        );
    }

    #[test]
    fn folded_groups_hide_their_rows() {
        let (mut b, ids) = space(0, 2);
        b.toggle_collapsed(Section::Tabs);
        let l = layout_space(b.active_space(), 240.0);
        assert_eq!(l.rect_of(SidebarItem::Tab(ids[0])), None);
        assert!(l.rect_of(SidebarItem::Header(Section::Tabs)).is_some());
        let (_, y) = l
            .rect_of(SidebarItem::Header(Section::Tabs))
            .unwrap()
            .center();
        assert_eq!(l.drop_target(y, false), Some((Section::Tabs, 2)));
    }

    #[test]
    fn hit_finds_rows_and_close_buttons() {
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
    }

    #[test]
    fn drop_target_picks_the_nearest_slot_in_any_group() {
        let (b, ids) = space(0, 3);
        let l = layout_space(b.active_space(), 240.0);
        let last = l.rect_of(SidebarItem::Tab(ids[2])).unwrap();
        assert_eq!(
            l.drop_target(last.center().1 + 4.0, false),
            Some((Section::Tabs, 2))
        );
        let pinned = l.rect_of(SidebarItem::Header(Section::Pinned)).unwrap();
        assert_eq!(l.drop_target(pinned.y, false), Some((Section::Pinned, 0)));
        assert_eq!(l.drop_target(9_000.0, false), Some((Section::Tabs, 2)));
        assert_eq!(l.drop_target(9_000.0, true), None);
    }

    #[test]
    fn dots_sit_right_of_the_brand() {
        let dots = space_dots(240.0, 800.0, 3);
        assert_eq!(dots.len(), 3);
        assert!((240.0 - dots[2].max_x() - SIDEBAR_PAD).abs() < 1e-9);
        assert!(dots[0].max_y() <= 800.0 && dots[0].y >= 800.0 - BOTTOM_BAR_HEIGHT);
        let brand = brand_frame(800.0);
        assert!(brand.y >= 800.0 - BOTTOM_BAR_HEIGHT);
        assert!(space_dots(MIN_SIDEBAR, 800.0, 3)[0].x >= brand.x + 60.0);
    }

    const MIN_SIDEBAR: f64 = crate::model::sidebar::MIN_WIDTH;

    #[test]
    fn toolbar_lines_up_with_the_traffic_lights() {
        let c = sidebar_chrome(240.0, Some((78.0, 14.0)));
        let buttons: Vec<_> = c.tools.iter().map(|(b, _)| *b).collect();
        assert_eq!(buttons, ToolbarButton::ALL);
        let toggle = c.tool(ToolbarButton::Sidebar).unwrap();
        assert!(toggle.x > 78.0);
        let reload = c.tool(ToolbarButton::Reload).unwrap();
        assert!((240.0 - reload.max_x() - (SIDEBAR_PAD - 2.0)).abs() < 1e-9);
        let (_, cy) = reload.center();
        assert!((cy - 14.0).abs() < 1e-9);
        let peeking = sidebar_chrome(240.0, Some((72.0, 8.0)));
        let (_, cy) = peeking.tool(ToolbarButton::Back).unwrap().center();
        assert!(
            (cy - TOOL_SIZE / 2.0).abs() < 1e-9,
            "clamped so the button stays inside"
        );
        let back = c.tool(ToolbarButton::Back).unwrap();
        assert_eq!(
            c.hit(back.x + 2.0, back.y + 2.0),
            Some(ChromeHit::Tool(ToolbarButton::Back))
        );
        assert_eq!(c.hit(40.0, c.address.y + 4.0), Some(ChromeHit::Address));
        assert!(c.address.max_y() < SPACE_TOP);
    }

    #[test]
    fn narrow_toolbar_drops_the_sidebar_button() {
        let c = sidebar_chrome(MIN_SIDEBAR, Some((78.0, 20.0)));
        assert_eq!(c.tool(ToolbarButton::Sidebar), None);
        assert!(c.tool(ToolbarButton::Back).unwrap().x > 78.0);
        let hidden = sidebar_chrome(MIN_SIDEBAR, None);
        assert!(hidden.tool(ToolbarButton::Sidebar).is_some());
    }

    #[test]
    fn pages_sit_side_by_side() {
        assert!((page_frame(1, 1, 240.0, 800.0, 0.0).x).abs() < 1e-9);
        assert!((page_frame(2, 1, 240.0, 800.0, 0.0).x - 240.0).abs() < 1e-9);
        assert!((page_frame(0, 1, 240.0, 800.0, 30.0).x + 210.0).abs() < 1e-9);
    }

    #[test]
    fn command_bar_is_centred_over_content() {
        let content = Rect::new(240.0, 8.0, 952.0, 784.0);
        let r = command_bar_frame(content, 3);
        assert!(((r.x - content.x) - (content.max_x() - r.max_x())).abs() < 1e-9);
        assert!((r.width - COMMAND_WIDTH).abs() < 1e-9);
        assert!(r.height > command_bar_frame(content, 0).height);
        let narrow = command_bar_frame(Rect::new(0.0, 0.0, 400.0, 600.0), 0);
        assert!(narrow.width <= 400.0);
    }
}
