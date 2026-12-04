//! Chrome geometry. Pure functions from model state to rectangles.
//!
//! All rectangles use a top-left origin with y growing down, in points. The
//! AppKit views are flipped to match, so these numbers go straight into frames.
//! Hit testing and drag targets use the same rectangles, so what is drawn and
//! what is clickable never drift apart.

mod agents;
mod chrome;
mod corners;
mod dock;
mod essentials;
mod hold;
mod listed;
mod page;
mod strip;

pub use self::agents::{AGENT_ROW_HEIGHT, AGENT_RULE_BAND};
pub use self::chrome::{ChromeLayout, RIGHT_LIGHTS_TOP, chrome_layout};
pub use self::corners::{CORNER_BAND, CornerRing, corner_ring};
pub use self::dock::{Dock, Docked, PanelSide, dock};
pub use self::essentials::{
    ESSENTIAL_GAP, ESSENTIAL_ICON, EssentialsGrid, TILE_MARKER, tile_icon, tile_marker, tile_radius,
};
pub use self::hold::{HOLD_SECS, Hold, HoldTarget};
pub use self::listed::FOLDER_INDENT;
pub use self::page::{
    CLEAR_WIDTH, DROP_LINE, DropTarget, SidebarHit, SidebarItem, SpaceLayout, layout_space,
};
pub use self::strip::{
    STRIP_GROUP_WIDTH, STRIP_HEIGHT, STRIP_ICON, STRIP_SPACE_MAX, STRIP_TAB_HEIGHT, STRIP_TAB_MAX,
    STRIP_TAB_MIN, StripBar, layout_strip, strip_bar, strip_page_frame,
};

#[cfg(test)]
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
/// Side of the copy button inside the address bar.
pub const COPY_SIZE: f64 = 26.0;
/// Horizontal padding inside the sidebar.
pub const SIDEBAR_PAD: f64 = space::S8;
/// Height of the space name above the tabs.
pub const HEADER_HEIGHT: f64 = 20.0;
/// Height of a group header: Pinned, Tabs, Agents.
pub const GROUP_HEIGHT: f64 = 26.0;
/// Gap after each group.
pub const GROUP_GAP: f64 = space::S8;
/// Height of a tab row.
pub const ROW_HEIGHT: f64 = 36.0;
/// Gap between tab rows.
pub const ROW_GAP: f64 = space::S4;
/// Width of the close target at the right end of a tab row.
pub const CLOSE_SIZE: f64 = 26.0;
/// Height of the space switcher at the bottom of the sidebar.
pub const BOTTOM_BAR_HEIGHT: f64 = 40.0;
/// Size of one space dot's click target.
pub const DOT_TARGET: f64 = 20.0;
/// Side of the Settings button in the sidebar's bottom bar: a toolbar button.
pub const SETTINGS_GEAR: f64 = TOOL_SIZE;
/// Gap between space dot targets.
pub const DOT_GAP: f64 = space::S4;
/// Inset around page content when the sidebar is expanded.
pub const CONTENT_INSET: f64 = space::S8;
/// Corner radius of the page sheet when inset.
pub const CONTENT_RADIUS: f64 = radius::SHEET;
/// How far past the window's left edge the hidden sidebar waits, so its shadow
/// is off screen too.
pub const PEEK_HIDE_GAP: f64 = space::S24;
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
    /// The copy button at the right end of the address bar.
    Copy,
}

/// Geometry of the sidebar's fixed top area: toolbar and address bar.
#[derive(Debug, Clone, PartialEq)]
pub struct SidebarChrome {
    /// Toolbar buttons that fit, left to right.
    pub tools: Vec<(ToolbarButton, Rect)>,
    /// The address bar.
    pub address: Rect,
    /// The copy button, inside the address bar at its right end.
    pub copy: Rect,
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
    let address = Rect::new(SIDEBAR_PAD, TRAFFIC_LIGHT_ZONE, inner, ADDRESS_HEIGHT);
    let inset = (ADDRESS_HEIGHT - COPY_SIZE) / 2.0;
    let copy = Rect::new(
        address.max_x() - inset - COPY_SIZE,
        address.y + inset,
        COPY_SIZE,
        COPY_SIZE,
    );
    SidebarChrome {
        tools,
        address,
        copy,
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
        if self.copy.contains(x, y) {
            return Some(ChromeHit::Copy);
        }
        if self.address.contains(x, y) {
            return Some(ChromeHit::Address);
        }
        self.tools
            .iter()
            .find(|(_, r)| r.contains(x, y))
            .map(|(b, _)| ChromeHit::Tool(*b))
    }
}

/// Click targets of the space dots, at the right of the sidebar's bottom bar.
#[must_use]
pub fn space_dots(width: f64, height: f64, count: usize) -> Vec<Rect> {
    #[allow(clippy::cast_precision_loss)]
    let n = count as f64;
    let total = n * DOT_TARGET + (n - 1.0).max(0.0) * DOT_GAP;
    // The new space button takes the far right, one gap past the last dot.
    let x0 = new_space_button(width, height).x - DOT_GAP - total;
    let y = height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - DOT_TARGET) / 2.0;
    (0..count)
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let i = i as f64;
            Rect::new(x0 + i * (DOT_TARGET + DOT_GAP), y, DOT_TARGET, DOT_TARGET)
        })
        .collect()
}

/// Frame of the name of the space you are in, in the sidebar's bottom bar. It
/// ends just before the space dots, `text` points wide, and is cut to the room
/// left after the agents button.
#[must_use]
pub fn space_name_frame(width: f64, height: f64, count: usize, text: f64) -> Rect {
    let end = space_dots(width, height, count)
        .first()
        .map_or_else(|| new_space_button(width, height).x, |d| d.x)
        - space::S4;
    let start = agents_button(height).max_x() + space::S4;
    let w = text.min(end - start).max(0.0);
    Rect::new(
        end - w,
        height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - BAR_TAG_HEIGHT) / 2.0,
        w,
        BAR_TAG_HEIGHT,
    )
}

/// Frame of the "New space" button at the right end of the sidebar's bottom bar.
#[must_use]
pub fn new_space_button(width: f64, height: f64) -> Rect {
    Rect::new(
        width - SIDEBAR_PAD - DOT_TARGET,
        height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - DOT_TARGET) / 2.0,
        DOT_TARGET,
        DOT_TARGET,
    )
}

/// Frame of the Settings button at the left end of the sidebar's bottom bar.
#[must_use]
pub fn settings_button(height: f64) -> Rect {
    // Centred where a dot-sized button would sit, so it mirrors the "+".
    Rect::new(
        SIDEBAR_PAD - (SETTINGS_GEAR - DOT_TARGET) / 2.0,
        height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - SETTINGS_GEAR) / 2.0,
        SETTINGS_GEAR,
        SETTINGS_GEAR,
    )
}

/// Frame of the Downloads button, after Settings in the sidebar's bottom bar.
/// It opens the Downloads card above it. A dot-sized target, like the "+". It
/// meets the gear's wider target, so the symbols sit as far apart as the
/// downloads and agents symbols do, and the space dots keep their room.
#[must_use]
pub fn downloads_button(height: f64) -> Rect {
    Rect::new(
        settings_button(height).max_x(),
        height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - DOT_TARGET) / 2.0,
        DOT_TARGET,
        DOT_TARGET,
    )
}

/// Frame of the Agents button, after Downloads in the sidebar's bottom bar. It
/// opens the agents page, with every agent and the site rules. A dot-sized
/// target, like the "+".
#[must_use]
pub fn agents_button(height: f64) -> Rect {
    Rect::new(
        downloads_button(height).max_x() + space::S4,
        height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - DOT_TARGET) / 2.0,
        DOT_TARGET,
        DOT_TARGET,
    )
}

/// Height of the tag slot in the sidebar's bottom bar.
pub const BAR_TAG_HEIGHT: f64 = 20.0;

/// Frame of the tag slot after the Agents button in the sidebar's bottom bar.
/// A private window says "Private" here. A normal window leaves it empty.
#[must_use]
pub fn bar_tag_frame(height: f64) -> Rect {
    Rect::new(
        agents_button(height).max_x() + space::S8,
        height - BOTTOM_BAR_HEIGHT + (BOTTOM_BAR_HEIGHT - BAR_TAG_HEIGHT) / 2.0,
        64.0,
        BAR_TAG_HEIGHT,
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

    #[test]
    fn expanded_puts_content_beside_the_sidebar() {
        let l = chrome_layout(1200.0, 800.0, &Sidebar::default(), false);
        assert_eq!(l.sidebar, Rect::new(0.0, 0.0, 240.0, 800.0));
        assert_eq!(l.content, Rect::new(240.0, 8.0, 952.0, 784.0));
        assert!(l.content_inset && l.traffic_lights && !l.sidebar_floats);
    }

    #[test]
    fn compact_goes_edge_to_edge_and_hides_the_sidebar() {
        let mut s = Sidebar::default();
        s.toggle_compact();
        let l = chrome_layout(1200.0, 800.0, &s, false);
        assert_eq!(l.content, Rect::new(0.0, 0.0, 1200.0, 800.0));
        assert!(l.sidebar.max_x() < 0.0);
        // The traffic lights live in the sidebar, so they go with it.
        assert!(!l.traffic_lights);
        s.set_peeking(true);
        let l = chrome_layout(1200.0, 800.0, &s, false);
        // Flush with the window: full height, no gap around it.
        assert_eq!(l.sidebar, Rect::new(0.0, 0.0, 240.0, 800.0));
        assert_eq!(l.sidebar_radius, 0.0);
        assert!(l.sidebar_floats && l.traffic_lights);
        assert_eq!(l.content, Rect::new(0.0, 0.0, 1200.0, 800.0));
    }

    #[test]
    fn fullscreen_hides_the_traffic_lights() {
        let mut s = Sidebar::default();
        assert!(!chrome_layout(1200.0, 800.0, &s, true).traffic_lights);
        s.toggle_compact();
        s.set_peeking(true);
        assert!(!chrome_layout(1200.0, 800.0, &s, true).traffic_lights);
    }

    #[test]
    fn dots_sit_right_of_the_tag() {
        let dots = space_dots(240.0, 800.0, 3);
        assert_eq!(dots.len(), 3);
        let plus = new_space_button(240.0, 800.0);
        assert!((240.0 - plus.max_x() - SIDEBAR_PAD).abs() < 1e-9);
        assert!((plus.x - dots[2].max_x() - DOT_GAP).abs() < 1e-9);
        assert!(
            (plus.y - dots[0].y).abs() < 1e-9,
            "the button sits in the dots' row"
        );
        assert!(dots[0].max_y() <= 800.0 && dots[0].y >= 800.0 - BOTTOM_BAR_HEIGHT);
        let tag = bar_tag_frame(800.0);
        assert!(tag.y >= 800.0 - BOTTOM_BAR_HEIGHT);
        let gear = settings_button(800.0);
        assert!(
            (gear.center().1 - dots[0].center().1).abs() < 1e-9,
            "settings sit in the dots' row"
        );
        assert!(
            gear.width >= TOOL_SIZE && gear.height >= TOOL_SIZE,
            "the gear is a full toolbar button"
        );
        assert!(gear.y >= 800.0 - BOTTOM_BAR_HEIGHT && gear.max_y() <= 800.0);
        assert!(
            (gear.center().0 - SIDEBAR_PAD - DOT_TARGET / 2.0).abs() < 1e-9,
            "the gear's centre mirrors the plus's"
        );
        assert!(gear.x >= 0.0);
        let downloads = downloads_button(800.0);
        assert!(gear.max_x() <= downloads.x, "downloads follow settings");
        assert!((downloads.center().1 - dots[0].center().1).abs() < 1e-9);
        let agents = agents_button(800.0);
        assert!(downloads.max_x() < agents.x, "agents follow downloads");
        assert!((agents.center().1 - dots[0].center().1).abs() < 1e-9);
        assert!(
            agents.max_x() + space::S8 <= tag.x,
            "the tag follows agents"
        );
        // The tag fades in a narrow sidebar, but the dots never reach agents.
        assert!(space_dots(240.0, 800.0, 3)[0].x >= tag.x + 56.0);
        assert!(space_dots(MIN_SIDEBAR, 800.0, 3)[0].x >= agents.max_x() + DOT_GAP);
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
    fn copy_button_sits_inside_the_address_bar_at_its_right_end() {
        let c = sidebar_chrome(240.0, Some((78.0, 14.0)));
        let a = c.address;
        assert!(c.copy.x > a.x && c.copy.max_x() < a.max_x());
        assert!(c.copy.y > a.y && c.copy.max_y() < a.max_y());
        let (_, cy) = c.copy.center();
        assert!((cy - (a.y + a.height / 2.0)).abs() < 1e-9);
        assert!((a.max_x() - c.copy.max_x() - (c.copy.y - a.y)).abs() < 1e-9);
        let (x, y) = c.copy.center();
        assert_eq!(c.hit(x, y), Some(ChromeHit::Copy));
        assert_eq!(c.hit(c.copy.x - 4.0, y), Some(ChromeHit::Address));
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

    #[test]
    fn the_space_name_sits_before_the_dots_and_fits_the_bar() {
        let (w, h) = (240.0, 800.0);
        let dots = space_dots(w, h, 3);
        // About "Personal", the first space's name, fits whole.
        let name = space_name_frame(w, h, 3, 56.0);
        assert!((name.max_x() + space::S4 - dots[0].x).abs() < 1e-9);
        assert!((name.width - 56.0).abs() < 1e-9);
        assert!(name.y >= h - BOTTOM_BAR_HEIGHT);
        let long = space_name_frame(w, h, 3, 900.0);
        assert!(
            long.x >= agents_button(h).max_x(),
            "a long name is cut short"
        );
    }
}
