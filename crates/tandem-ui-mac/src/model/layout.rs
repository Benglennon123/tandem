//! Chrome geometry. Pure functions from model state to rectangles.
//!
//! All rectangles use a top-left origin with y growing down, in points. The
//! AppKit views are flipped to match, so these numbers go straight into frames.
//! Hit testing and drag targets use the same rectangles, so what is drawn and
//! what is clickable never drift apart.

use tandem_core::TabId;

use super::browser::{Section, Space};
use super::sidebar::Sidebar;

/// Space kept clear at the top of the sidebar for the traffic lights.
pub const TRAFFIC_LIGHT_ZONE: f64 = 44.0;
/// Horizontal padding inside the sidebar.
pub const SIDEBAR_PAD: f64 = 10.0;
/// Height of the space name above the tabs.
pub const HEADER_HEIGHT: f64 = 20.0;
/// Height of a pinned tab tile.
pub const TILE_HEIGHT: f64 = 40.0;
/// Narrowest pinned tab tile before the grid drops a column.
pub const MIN_TILE_WIDTH: f64 = 52.0;
/// Gap between pinned tiles.
pub const TILE_GAP: f64 = 8.0;
/// Gap between the pinned grid and the tab list.
pub const SECTION_GAP: f64 = 14.0;
/// Height of a tab row.
pub const ROW_HEIGHT: f64 = 32.0;
/// Gap between tab rows.
pub const ROW_GAP: f64 = 2.0;
/// Width of the close target at the right end of a tab row.
pub const CLOSE_SIZE: f64 = 26.0;
/// Height of the space switcher at the bottom of the sidebar.
pub const BOTTOM_BAR_HEIGHT: f64 = 40.0;
/// Size of one space dot's click target.
pub const DOT_TARGET: f64 = 20.0;
/// Gap between space dot targets.
pub const DOT_GAP: f64 = 4.0;
/// Inset around page content when the sidebar is expanded.
pub const CONTENT_INSET: f64 = 8.0;
/// Corner radius of page content when inset.
pub const CONTENT_RADIUS: f64 = 10.0;
/// Inset of the peeking sidebar from the window edges.
pub const PEEK_INSET: f64 = 6.0;
/// Corner radius of the peeking sidebar.
pub const PEEK_RADIUS: f64 = 12.0;
/// Widest command bar.
pub const COMMAND_WIDTH: f64 = 640.0;
/// Height of the command bar's input line.
pub const COMMAND_INPUT_HEIGHT: f64 = 54.0;
/// Height of one command bar result.
pub const COMMAND_ROW_HEIGHT: f64 = 44.0;
/// Padding above and below the command bar results.
pub const COMMAND_LIST_PAD: f64 = 6.0;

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
#[must_use]
pub fn chrome_layout(width: f64, height: f64, sidebar: &Sidebar) -> ChromeLayout {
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
            traffic_lights: true,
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
        content: Rect::new(0.0, 0.0, width, height),
        content_radius: 0.0,
        content_inset: false,
        traffic_lights: sidebar.is_peeking(),
    }
}

/// Something drawn in a space's sidebar page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SidebarItem {
    /// A pinned tab tile.
    Pinned(TabId),
    /// A tab row.
    Tab(TabId),
    /// The new tab row at the end of the list.
    NewTab,
}

impl SidebarItem {
    /// The tab this item shows, if any.
    #[must_use]
    pub fn tab(self) -> Option<TabId> {
        match self {
            Self::Pinned(t) | Self::Tab(t) => Some(t),
            Self::NewTab => None,
        }
    }

    /// The section this item belongs to, if it is a tab.
    #[must_use]
    pub fn section(self) -> Option<Section> {
        match self {
            Self::Pinned(_) => Some(Section::Pinned),
            Self::Tab(_) => Some(Section::Tabs),
            Self::NewTab => None,
        }
    }
}

/// What a point in the sidebar lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarHit {
    /// A tile or row.
    Item(SidebarItem),
    /// The close button of a tab row.
    Close(TabId),
}

/// Geometry of one space's page in the sidebar.
#[derive(Debug, Clone, PartialEq)]
pub struct SpaceLayout {
    /// Where the space name goes.
    pub header: Rect,
    /// Tiles and rows, in drawing order.
    pub items: Vec<(SidebarItem, Rect)>,
    /// Bottom of the last item.
    pub height: f64,
}

/// Number of pinned tile columns for a sidebar width.
#[must_use]
pub fn pinned_columns(width: f64) -> usize {
    let inner = width - 2.0 * SIDEBAR_PAD;
    let fit = ((inner + TILE_GAP) / (MIN_TILE_WIDTH + TILE_GAP)).floor();
    // Bounded to 2..=4 before converting, so the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cols = fit.clamp(2.0, 4.0) as usize;
    cols
}

/// Lays out one space's page for a sidebar width.
#[must_use]
pub fn layout_space(space: &Space, width: f64) -> SpaceLayout {
    let inner = (width - 2.0 * SIDEBAR_PAD).max(0.0);
    let mut y = TRAFFIC_LIGHT_ZONE;
    let header = Rect::new(SIDEBAR_PAD + 4.0, y, inner - 4.0, HEADER_HEIGHT);
    y += HEADER_HEIGHT + 8.0;

    let mut items = Vec::with_capacity(space.len() + 1);
    let pinned = space.pinned();
    if !pinned.is_empty() {
        let cols = pinned_columns(width);
        #[allow(clippy::cast_precision_loss)]
        let colsf = cols as f64;
        let tile_w = (inner - (colsf - 1.0) * TILE_GAP) / colsf;
        for (i, id) in pinned.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let (col, row) = ((i % cols) as f64, (i / cols) as f64);
            items.push((
                SidebarItem::Pinned(*id),
                Rect::new(
                    SIDEBAR_PAD + col * (tile_w + TILE_GAP),
                    y + row * (TILE_HEIGHT + TILE_GAP),
                    tile_w,
                    TILE_HEIGHT,
                ),
            ));
        }
        let rows = pinned.len().div_ceil(cols);
        #[allow(clippy::cast_precision_loss)]
        let rowsf = rows as f64;
        y += rowsf * (TILE_HEIGHT + TILE_GAP) - TILE_GAP + SECTION_GAP;
    }
    for id in space.tabs() {
        items.push((
            SidebarItem::Tab(*id),
            Rect::new(SIDEBAR_PAD, y, inner, ROW_HEIGHT),
        ));
        y += ROW_HEIGHT + ROW_GAP;
    }
    items.push((
        SidebarItem::NewTab,
        Rect::new(SIDEBAR_PAD, y, inner, ROW_HEIGHT),
    ));
    SpaceLayout {
        header,
        items,
        height: y + ROW_HEIGHT,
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

    /// Where in a section a dragged item would land: the slot nearest the point.
    #[must_use]
    pub fn drop_index(&self, section: Section, x: f64, y: f64) -> Option<usize> {
        self.items
            .iter()
            .filter(|(i, _)| i.section() == Some(section))
            .enumerate()
            .min_by(|(_, (_, a)), (_, (_, b))| {
                distance(a.center(), (x, y)).total_cmp(&distance(b.center(), (x, y)))
            })
            .map(|(i, _)| i)
    }
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
}

/// Click targets of the space dots, centred in the bottom bar of a sidebar.
#[must_use]
pub fn space_dots(width: f64, height: f64, count: usize) -> Vec<Rect> {
    #[allow(clippy::cast_precision_loss)]
    let n = count as f64;
    let total = n * DOT_TARGET + (n - 1.0).max(0.0) * DOT_GAP;
    let x0 = (width - total) / 2.0;
    let y = height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - DOT_TARGET) / 2.0;
    (0..count)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let i = i as f64;
            Rect::new(x0 + i * (DOT_TARGET + DOT_GAP), y, DOT_TARGET, DOT_TARGET)
        })
        .collect()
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
        let l = chrome_layout(1200.0, 800.0, &Sidebar::default());
        assert_eq!(l.sidebar, Rect::new(0.0, 0.0, 240.0, 800.0));
        assert_eq!(l.content, Rect::new(240.0, 8.0, 952.0, 784.0));
        assert!(l.content_inset && l.traffic_lights && !l.sidebar_floats);
    }

    #[test]
    fn compact_goes_edge_to_edge_and_hides_the_sidebar() {
        let mut s = Sidebar::default();
        s.toggle_compact();
        let l = chrome_layout(1200.0, 800.0, &s);
        assert_eq!(l.content, Rect::new(0.0, 0.0, 1200.0, 800.0));
        assert!(l.sidebar.max_x() < 0.0);
        assert!(!l.traffic_lights);
        s.set_peeking(true);
        let l = chrome_layout(1200.0, 800.0, &s);
        assert_eq!(l.sidebar.x, PEEK_INSET);
        assert!(l.sidebar_floats && l.traffic_lights);
        assert_eq!(l.content, Rect::new(0.0, 0.0, 1200.0, 800.0));
    }

    #[test]
    fn pinned_grid_wraps_then_list_follows() {
        let (b, ids) = space(4, 2);
        let l = layout_space(b.active_space(), 240.0);
        assert_eq!(pinned_columns(240.0), 3);
        let r0 = l.rect_of(SidebarItem::Pinned(ids[0])).unwrap();
        let r3 = l.rect_of(SidebarItem::Pinned(ids[3])).unwrap();
        assert!((r3.y - (r0.y + TILE_HEIGHT + TILE_GAP)).abs() < 1e-9);
        assert!((r3.x - r0.x).abs() < 1e-9);
        let t0 = l.rect_of(SidebarItem::Tab(ids[4])).unwrap();
        assert!(t0.y > r3.max_y());
        let new_tab = l.rect_of(SidebarItem::NewTab).unwrap();
        assert!((new_tab.y - (t0.y + 2.0 * (ROW_HEIGHT + ROW_GAP))).abs() < 1e-9);
    }

    #[test]
    fn columns_follow_width() {
        assert_eq!(pinned_columns(180.0), 2);
        assert_eq!(pinned_columns(420.0), 4);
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
    fn drop_index_picks_the_nearest_slot() {
        let (b, ids) = space(0, 3);
        let l = layout_space(b.active_space(), 240.0);
        let last = l.rect_of(SidebarItem::Tab(ids[2])).unwrap();
        assert_eq!(
            l.drop_index(Section::Tabs, 50.0, last.max_y() + 40.0),
            Some(2)
        );
        assert_eq!(l.drop_index(Section::Tabs, 50.0, 0.0), Some(0));
        assert_eq!(l.drop_index(Section::Pinned, 50.0, 0.0), None);
    }

    #[test]
    fn dots_are_centred_in_the_bottom_bar() {
        let dots = space_dots(240.0, 800.0, 3);
        assert_eq!(dots.len(), 3);
        let left = dots[0].x;
        let right = 240.0 - dots[2].max_x();
        assert!((left - right).abs() < 1e-9);
        assert!(dots[0].max_y() <= 800.0 && dots[0].y >= 800.0 - BOTTOM_BAR_HEIGHT);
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
