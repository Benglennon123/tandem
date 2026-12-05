//! Where a web panel goes: beside the page or over it, its header, the grip that
//! drags its width, and the icons that open panels.
//!
//! A panel sits across the page from the sidebar, so the selected tab still runs
//! into its page. With tabs on top it sits at the right. An agent panel there
//! keeps the window's edge and the web panel sits between it and the page.
//! Docked, the page narrows to make room, as for the agent panel. Floating, it is a
//! card over the page and the page keeps its width. A docked panel that would
//! leave the page too narrow floats instead.

use tandem_settings::{PANEL_MAX_WIDTH as MAX_WIDTH, PANEL_MIN_WIDTH as MIN_WIDTH, PanelMode};

use crate::model::layout::{
    CONTENT_INSET, CONTENT_RADIUS, ChromeLayout, PanelSide, Rect, SIDEBAR_PAD, TOOL_GAP, TOOL_SIZE,
};
use crate::model::sidebar::SidebarSide;
use crate::tokens::agent_panel::MIN_PAGE;
use crate::tokens::space;
use crate::tokens::web_panel::{FLOAT_INSET, GAP, GRIP, HEADER, ICON, REVEAL};

/// The side of the page a panel takes: across from the sidebar.
#[must_use]
pub fn side_for(sidebar: SidebarSide) -> PanelSide {
    PanelSide::across_from(sidebar)
}

/// Where the open panel went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelPlace {
    /// The panel, in window coordinates.
    pub frame: Rect,
    /// True when it floats over the page rather than sitting beside it.
    pub floating: bool,
}

/// The window with the open panel placed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// The window, the page narrowed when the panel docks.
    pub chrome: ChromeLayout,
    /// The panel, or `None` when none is open.
    pub panel: Option<PanelPlace>,
}

/// Places a panel `width` wide on `side` of the page, as `mode` asks. `None`
/// places nothing.
#[must_use]
pub fn place(chrome: ChromeLayout, open: Option<(f64, PanelMode)>, side: PanelSide) -> Placed {
    let Some((width, mode)) = open else {
        return Placed {
            chrome,
            panel: None,
        };
    };
    let width = clamp_width(width);
    if mode == PanelMode::Docked
        && let Some(placed) = dock(chrome, width, side)
    {
        return placed;
    }
    Placed {
        chrome,
        panel: Some(PanelPlace {
            frame: float(chrome.content, width, side),
            floating: true,
        }),
    }
}

/// Docks the panel beside the page, or `None` when the page would get narrower
/// than [`MIN_PAGE`]. A page that fills the window is inset first, so the panel
/// and the page sit on the desk side by side.
fn dock(chrome: ChromeLayout, width: f64, side: PanelSide) -> Option<Placed> {
    let mut out = chrome;
    if !chrome.content_inset {
        let c = chrome.content;
        out.content = Rect::new(
            c.x + CONTENT_INSET,
            c.y + CONTENT_INSET,
            (c.width - CONTENT_INSET * 2.0).max(0.0),
            (c.height - CONTENT_INSET * 2.0).max(0.0),
        );
        out.content_radius = CONTENT_RADIUS;
        out.content_inset = true;
    }
    let c = out.content;
    let page = c.width - width - GAP;
    if page < MIN_PAGE {
        return None;
    }
    let (page_x, panel_x) = match side {
        PanelSide::Left => (c.x + width + GAP, c.x),
        PanelSide::Right => (c.x, c.max_x() - width),
    };
    out.content = Rect::new(page_x, c.y, page, c.height);
    Some(Placed {
        chrome: out,
        panel: Some(PanelPlace {
            frame: Rect::new(panel_x, c.y, width, c.height),
            floating: false,
        }),
    })
}

/// A floating panel's card over `content`, on `side`, never wider than the page.
fn float(content: Rect, width: f64, side: PanelSide) -> Rect {
    let room = (content.width - FLOAT_INSET * 2.0).max(0.0);
    let w = width.min(room);
    let x = match side {
        PanelSide::Left => content.x + FLOAT_INSET,
        PanelSide::Right => content.max_x() - FLOAT_INSET - w,
    };
    Rect::new(
        x,
        content.y + FLOAT_INSET,
        w,
        (content.height - FLOAT_INSET * 2.0).max(0.0),
    )
}

/// A width held between the narrowest and widest a panel gets.
#[must_use]
pub fn clamp_width(width: f64) -> f64 {
    width.clamp(f64::from(MIN_WIDTH), f64::from(MAX_WIDTH))
}

/// The strip along the panel's inner edge, the one facing the page, that drags
/// its width. In window coordinates.
#[must_use]
pub fn grip(frame: Rect, side: PanelSide) -> Rect {
    let edge = match side {
        PanelSide::Left => frame.max_x(),
        PanelSide::Right => frame.x,
    };
    Rect::new(edge - GRIP / 2.0, frame.y, GRIP, frame.height)
}

/// The width a drag of the grip to window `x` gives a panel placed at `frame`.
/// Whole points, held in range.
#[must_use]
pub fn width_at(frame: Rect, side: PanelSide, x: f64) -> f64 {
    let raw = match side {
        PanelSide::Left => x - frame.x,
        PanelSide::Right => frame.max_x() - x,
    };
    clamp_width(raw.round())
}

/// A button in a panel's header.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelPart {
    /// Back in the panel's history.
    Back,
    /// Forward in the panel's history.
    Forward,
    /// Reload, or stop while it loads.
    Reload,
    /// Float the panel over the page, or dock it beside the page.
    Mode,
    /// Close the panel. Its page stays loaded.
    Close,
}

/// A panel's header, in the panel's coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    /// The buttons, left to right.
    pub parts: Vec<(PanelPart, Rect)>,
    /// Where the site and page title go.
    pub title: Rect,
}

/// Lays out the header of a panel `width` wide: history buttons at the left,
/// the site in the middle, the dock and close buttons at the right.
#[must_use]
pub fn header(width: f64) -> Header {
    let y = (HEADER - TOOL_SIZE) / 2.0;
    let at = |x: f64| Rect::new(x, y, TOOL_SIZE, TOOL_SIZE);
    let step = TOOL_SIZE + TOOL_GAP;
    let left = SIDEBAR_PAD - 2.0;
    let close = at(width - left - TOOL_SIZE);
    let mode = at(close.x - step);
    let mut parts = vec![
        (PanelPart::Back, at(left)),
        (PanelPart::Forward, at(left + step)),
        (PanelPart::Reload, at(left + 2.0 * step)),
    ];
    let title_x = left + 3.0 * step + space::S4;
    parts.push((PanelPart::Mode, mode));
    parts.push((PanelPart::Close, close));
    Header {
        parts,
        title: Rect::new(
            title_x,
            0.0,
            (mode.x - space::S4 - title_x).max(0.0),
            HEADER,
        ),
    }
}

/// The header button under a point in the panel's coordinates.
#[must_use]
pub fn header_hit(header: &Header, x: f64, y: f64) -> Option<PanelPart> {
    header
        .parts
        .iter()
        .find(|(_, r)| r.contains(x, y))
        .map(|(p, _)| *p)
}

/// The page of a panel `width` by `height`: all of it. The header comes in over
/// its top only while the pointer is there.
#[must_use]
pub fn page_frame(width: f64, height: f64) -> Rect {
    Rect::new(0.0, 0.0, width, height)
}

/// Whether a panel's header shows with the pointer at window `x`, `y`, for a
/// panel at `card`. A hidden header comes in when the pointer reaches the strip
/// along the panel's top edge. A shown one stays while the pointer is over it.
#[must_use]
pub fn header_wanted(card: Rect, x: f64, y: f64, shown: bool) -> bool {
    let reach = if shown { HEADER } else { REVEAL };
    x >= card.x && x < card.max_x() && y >= card.y && y < card.y + reach
}

/// The icons that open panels, then the "+" that adds the page showing, in the
/// bar's coordinates.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PanelBar {
    /// The bar's height. Zero with no panels: the bar takes no room.
    pub height: f64,
    /// One icon per panel, in order.
    pub icons: Vec<Rect>,
    /// The "+" after the last icon.
    pub add: Option<Rect>,
}

/// What a point on the bar lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarHit {
    /// The icon of the panel at this index.
    Icon(usize),
    /// The "+".
    Add,
}

impl PanelBar {
    /// What lies under a point in the bar's coordinates.
    #[must_use]
    pub fn hit(&self, x: f64, y: f64) -> Option<BarHit> {
        if let Some(i) = self.icons.iter().position(|r| r.contains(x, y)) {
            return Some(BarHit::Icon(i));
        }
        self.add.filter(|r| r.contains(x, y)).map(|_| BarHit::Add)
    }
}

/// The icons in the sidebar's tool shelf for `count` panels, in a room
/// `width` wide right of the tools. Icons run left to right, each row ending at
/// the room's right edge, and wrap into more rows when they run out of room.
/// The tool step matches the toolbar's. With no panels there is no bar: the
/// first panel is added from the tab menu or the command bar.
#[must_use]
pub fn shelf_bar(count: usize, width: f64) -> PanelBar {
    if count == 0 {
        return PanelBar::default();
    }
    let step = ICON + TOOL_GAP;
    let slots = count + 1;
    // Whole icons per row, at least one. Small, so the casts are exact.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let per_row = (((width + TOOL_GAP) / step).floor() as usize).max(1);
    let rows = slots.div_ceil(per_row);
    let at = |i: usize| {
        let (row, col) = (i / per_row, i % per_row);
        // The last row may be short. It still ends at the right edge.
        let in_row = if row + 1 == rows {
            slots - row * per_row
        } else {
            per_row
        };
        #[allow(clippy::cast_precision_loss)]
        let (row, col, in_row) = (row as f64, col as f64, in_row as f64);
        let left = width - in_row * step + TOOL_GAP;
        Rect::new(left + col * step, row * (ICON + space::S4), ICON, ICON)
    };
    let add = at(count);
    #[allow(clippy::cast_precision_loss)]
    let height = rows as f64 * (ICON + space::S4) - space::S4;
    PanelBar {
        height,
        icons: (0..count).map(at).collect(),
        add: Some(add),
    }
}

/// The icons in one row ending at `right`, centred on `mid`, for the tab
/// strip's toolbar row. Their width is [`strip_width`].
#[must_use]
pub fn strip_bar(count: usize, right: f64, mid: f64) -> PanelBar {
    if count == 0 {
        return PanelBar::default();
    }
    let step = TOOL_SIZE + TOOL_GAP;
    let left = right - strip_width(count);
    let y = mid - TOOL_SIZE / 2.0;
    #[allow(clippy::cast_precision_loss)]
    let at = |i: usize| Rect::new(left + i as f64 * step, y, TOOL_SIZE, TOOL_SIZE);
    PanelBar {
        height: TOOL_SIZE,
        icons: (0..count).map(at).collect(),
        add: Some(at(count)),
    }
}

/// Room the strip keeps for `count` panel icons and the "+", or none for none.
#[must_use]
pub fn strip_width(count: usize) -> f64 {
    if count == 0 {
        return 0.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let n = (count + 1) as f64;
    n * TOOL_SIZE + (n - 1.0) * TOOL_GAP
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inset(width: f64) -> ChromeLayout {
        ChromeLayout {
            sidebar: Rect::new(0.0, 0.0, 240.0, 800.0),
            sidebar_radius: 0.0,
            sidebar_floats: false,
            content: Rect::new(240.0, 8.0, width, 784.0),
            content_radius: CONTENT_RADIUS,
            content_inset: true,
            traffic_lights: true,
        }
    }

    #[test]
    fn panels_take_the_sidebars_side() {
        assert_eq!(side_for(SidebarSide::Left), PanelSide::Right);
        assert_eq!(side_for(SidebarSide::Top), PanelSide::Right);
        assert_eq!(side_for(SidebarSide::Right), PanelSide::Left);
    }

    #[test]
    fn nothing_open_changes_nothing() {
        let c = inset(1200.0);
        assert_eq!(place(c, None, PanelSide::Left).chrome, c);
        assert_eq!(place(c, None, PanelSide::Left).panel, None);
    }

    #[test]
    fn docked_on_the_left_the_page_moves_right() {
        let p = place(
            inset(1200.0),
            Some((400.0, PanelMode::Docked)),
            PanelSide::Left,
        );
        let panel = p.panel.unwrap();
        assert!(!panel.floating);
        assert_eq!(panel.frame, Rect::new(240.0, 8.0, 400.0, 784.0));
        assert_eq!(p.chrome.content.x, 240.0 + 400.0 + GAP);
        assert_eq!(p.chrome.content.max_x(), 1440.0);
    }

    #[test]
    fn docked_on_the_right_the_page_keeps_its_left() {
        let p = place(
            inset(1200.0),
            Some((400.0, PanelMode::Docked)),
            PanelSide::Right,
        );
        let panel = p.panel.unwrap();
        assert_eq!(panel.frame.max_x(), 1440.0);
        assert_eq!(p.chrome.content.x, 240.0);
        assert_eq!(p.chrome.content.max_x() + GAP, panel.frame.x);
    }

    #[test]
    fn a_page_too_narrow_to_dock_beside_gets_a_floating_panel() {
        let c = inset(800.0);
        let p = place(c, Some((400.0, PanelMode::Docked)), PanelSide::Left);
        let panel = p.panel.unwrap();
        assert!(panel.floating);
        assert_eq!(p.chrome, c, "a floating panel leaves the page alone");
    }

    #[test]
    fn floating_sits_inside_the_page_on_its_side() {
        let c = inset(1200.0);
        let left = place(c, Some((400.0, PanelMode::Floating)), PanelSide::Left);
        let f = left.panel.unwrap().frame;
        assert_eq!(left.chrome, c);
        assert_eq!(f, Rect::new(248.0, 16.0, 400.0, 768.0));
        let right = place(c, Some((400.0, PanelMode::Floating)), PanelSide::Right);
        assert_eq!(right.panel.unwrap().frame.max_x(), c.content.max_x() - 8.0);
        let tiny = place(
            inset(300.0),
            Some((400.0, PanelMode::Floating)),
            PanelSide::Left,
        );
        assert_eq!(tiny.panel.unwrap().frame.width, 284.0);
    }

    #[test]
    fn compact_mode_insets_the_page_before_docking() {
        let full = ChromeLayout {
            sidebar: Rect::new(-264.0, 0.0, 240.0, 800.0),
            sidebar_radius: 0.0,
            sidebar_floats: true,
            content: Rect::new(0.0, 0.0, 1440.0, 800.0),
            content_radius: 0.0,
            content_inset: false,
            traffic_lights: false,
        };
        let p = place(full, Some((400.0, PanelMode::Docked)), PanelSide::Left);
        assert_eq!(p.panel.unwrap().frame, Rect::new(8.0, 8.0, 400.0, 784.0));
        assert!(p.chrome.content_inset);
        assert_eq!(p.chrome.content_radius, CONTENT_RADIUS);
        assert_eq!(p.chrome.content.max_x(), 1432.0);
    }

    #[test]
    fn widths_hold_in_range() {
        let p = place(
            inset(1200.0),
            Some((50.0, PanelMode::Docked)),
            PanelSide::Left,
        );
        assert_eq!(p.panel.unwrap().frame.width, f64::from(MIN_WIDTH));
        assert_eq!(clamp_width(5000.0), f64::from(MAX_WIDTH));
    }

    #[test]
    fn the_grip_sits_on_the_edge_facing_the_page_and_drags_the_width() {
        let frame = Rect::new(240.0, 8.0, 400.0, 784.0);
        let g = grip(frame, PanelSide::Left);
        assert_eq!(g.x + GRIP / 2.0, 640.0);
        assert_eq!(width_at(frame, PanelSide::Left, 700.4), 460.0);
        assert_eq!(
            width_at(frame, PanelSide::Left, 250.0),
            f64::from(MIN_WIDTH)
        );
        let right = Rect::new(1000.0, 8.0, 400.0, 784.0);
        assert_eq!(grip(right, PanelSide::Right).x + GRIP / 2.0, 1000.0);
        assert_eq!(width_at(right, PanelSide::Right, 900.0), 500.0);
    }

    #[test]
    fn the_header_keeps_history_left_and_dock_and_close_right() {
        let h = header(400.0);
        let parts: Vec<_> = h.parts.iter().map(|(p, _)| *p).collect();
        assert_eq!(
            parts,
            [
                PanelPart::Back,
                PanelPart::Forward,
                PanelPart::Reload,
                PanelPart::Mode,
                PanelPart::Close
            ]
        );
        let close = h.parts[4].1;
        assert_eq!(close.max_x(), 400.0 - SIDEBAR_PAD + 2.0);
        assert!(h.title.x > h.parts[2].1.max_x());
        assert!(h.title.max_x() < h.parts[3].1.x);
        let (cx, cy) = close.center();
        assert_eq!(header_hit(&h, cx, cy), Some(PanelPart::Close));
        assert_eq!(header_hit(&h, h.title.center().0, cy), None);
        assert_eq!(page_frame(400.0, 700.0), Rect::new(0.0, 0.0, 400.0, 700.0));
    }

    #[test]
    fn the_header_comes_in_at_the_top_edge_and_stays_while_the_pointer_is_on_it() {
        let card = Rect::new(800.0, 8.0, 400.0, 700.0);
        // Hidden: the page keeps all but the thin strip at the top.
        assert!(header_wanted(card, 900.0, 8.0, false));
        assert!(header_wanted(card, 900.0, 8.0 + REVEAL - 1.0, false));
        assert!(!header_wanted(card, 900.0, 8.0 + REVEAL + 1.0, false));
        // Shown: it stays over its own height, then goes.
        assert!(header_wanted(card, 900.0, 8.0 + HEADER - 1.0, true));
        assert!(!header_wanted(card, 900.0, 8.0 + HEADER + 1.0, true));
        // Never from outside the panel.
        assert!(!header_wanted(card, 790.0, 10.0, false));
        assert!(!header_wanted(card, 1201.0, 10.0, true));
        assert!(!header_wanted(card, 900.0, 4.0, true));
    }

    #[test]
    fn no_panels_no_bar() {
        assert_eq!(shelf_bar(0, 240.0), PanelBar::default());
        assert_eq!(strip_bar(0, 900.0, 57.0), PanelBar::default());
        assert_eq!(strip_width(0), 0.0);
    }

    #[test]
    fn shelf_icons_end_at_the_right_and_wrap() {
        // 122 pt of room, 30 pt a step: 4 slots a row.
        let bar = shelf_bar(2, 122.0);
        let add = bar.add.unwrap();
        assert_eq!(add.max_x(), 122.0, "the plus ends the row");
        assert_eq!(bar.icons[0].y, add.y);
        assert_eq!(bar.height, ICON);
        let wide = shelf_bar(5, 122.0);
        assert!(wide.icons[4].y > wide.icons[0].y, "the fifth wraps");
        assert_eq!(wide.icons[3].max_x(), 122.0);
        assert_eq!(
            wide.add.unwrap().max_x(),
            122.0,
            "a short row still ends right"
        );
        assert_eq!(wide.height, 2.0 * ICON + space::S4);
        let (x, y) = wide.icons[2].center();
        assert_eq!(wide.hit(x, y), Some(BarHit::Icon(2)));
        let (x, y) = wide.add.unwrap().center();
        assert_eq!(wide.hit(x, y), Some(BarHit::Add));
        assert_eq!(wide.hit(1.0, 60.0), None);
        // Too narrow for two: one a row.
        let thin = shelf_bar(1, 20.0);
        assert!(thin.add.unwrap().y > thin.icons[0].y);
    }

    #[test]
    fn strip_icons_end_at_the_right_edge_given() {
        let bar = strip_bar(2, 900.0, 57.0);
        assert_eq!(bar.add.unwrap().max_x(), 900.0);
        assert_eq!(bar.icons[0].x, 900.0 - strip_width(2));
        assert_eq!(bar.icons[0].center().1, 57.0);
    }
}
