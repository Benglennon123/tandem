//! The agent panel docked beside an agent's page. The page sheet narrows to make
//! room, so the panel never covers the page: it sits on the desk next to it, a
//! second sheet with its own corners.
//!
//! Open, the panel holds the agent's state, "Take over" and its steps. Folded, it
//! is a rail of icons. In a window too narrow for the open panel beside the
//! page, the page keeps the rail's room and the open panel floats over the
//! page's edge, so opening it always works. Narrower still hides it.

use super::{CONTENT_INSET, CONTENT_RADIUS, ChromeLayout, Rect};
use crate::model::sidebar::SidebarSide;
use crate::tokens::agent_panel::{GAP, MIN_PAGE, RAIL, WIDTH};

/// How the panel shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    /// Open, with the agent's steps.
    Open,
    /// Folded to a rail of icons.
    Rail,
}

impl Dock {
    /// The panel's width.
    #[must_use]
    pub fn width(self) -> f64 {
        match self {
            Self::Open => WIDTH,
            Self::Rail => RAIL,
        }
    }
}

/// Which side of the page the panel docks on: across from the sidebar, so the
/// page sits between your tabs and your agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelSide {
    /// The panel at the page's left, for a sidebar on the right.
    Left,
    /// The panel at the page's right, for a sidebar on the left or on top.
    Right,
}

impl PanelSide {
    /// The side across from a sidebar on `sidebar`.
    #[must_use]
    pub fn across_from(sidebar: SidebarSide) -> Self {
        match sidebar {
            SidebarSide::Right => Self::Left,
            SidebarSide::Left | SidebarSide::Top => Self::Right,
        }
    }
}

/// The panel docked beside the page, and where it went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Docked {
    /// The window with the page narrowed for the panel.
    pub chrome: ChromeLayout,
    /// The panel, or `None` when there is no room.
    pub panel: Option<Rect>,
    /// How it shows, which may be folded for room.
    pub dock: Option<Dock>,
}

/// Docks the panel, shown as `want`, on `side` of `chrome`'s page. When the
/// page would get narrower than [`MIN_PAGE`] beside the open panel, the page
/// makes room for the rail only and the open panel floats over its edge. The
/// panel is left out when even the rail does not fit. A page that fills the window is inset
/// first, so the panel and the page sit on the desk side by side.
#[must_use]
pub fn dock(chrome: ChromeLayout, want: Option<Dock>, side: PanelSide) -> Docked {
    let none = Docked {
        chrome,
        panel: None,
        dock: None,
    };
    let Some(want) = want else {
        return none;
    };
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
    let fits = |d: Dock| c.width - d.width() - GAP >= MIN_PAGE;
    // The room the page gives up: the open panel's when it fits, else the rail's.
    let room = match want {
        Dock::Open if fits(Dock::Open) => Dock::Open,
        _ if fits(Dock::Rail) => Dock::Rail,
        _ => return none,
    };
    let page_w = c.width - room.width() - GAP;
    let page_x = match side {
        PanelSide::Right => c.x,
        PanelSide::Left => c.x + room.width() + GAP,
    };
    out.content = Rect::new(page_x, c.y, page_w, c.height);
    // Opened in a narrow window, the panel keeps its width and floats over the
    // page's edge instead of refusing to open.
    let dock = want;
    let w = dock.width().min(c.width);
    let panel_x = match side {
        PanelSide::Right => c.max_x() - w,
        PanelSide::Left => c.x,
    };
    Docked {
        chrome: out,
        panel: Some(Rect::new(panel_x, c.y, w, c.height)),
        dock: Some(dock),
    }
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
    fn the_page_narrows_and_the_panel_takes_its_right() {
        let d = dock(inset(1200.0), Some(Dock::Open), PanelSide::Right);
        let panel = d.panel.unwrap();
        assert_eq!(d.dock, Some(Dock::Open));
        assert_eq!(panel.max_x(), 1440.0);
        assert_eq!(panel.width, WIDTH);
        assert_eq!((panel.y, panel.height), (8.0, 784.0));
        assert_eq!(d.chrome.content.max_x() + GAP, panel.x);
        assert_eq!(d.chrome.content.x, 240.0);
    }

    #[test]
    fn a_right_sidebar_puts_the_panel_at_the_page_left() {
        assert_eq!(PanelSide::across_from(SidebarSide::Right), PanelSide::Left);
        assert_eq!(PanelSide::across_from(SidebarSide::Left), PanelSide::Right);
        assert_eq!(PanelSide::across_from(SidebarSide::Top), PanelSide::Right);
        let d = dock(inset(1200.0), Some(Dock::Open), PanelSide::Left);
        let panel = d.panel.unwrap();
        assert_eq!(panel.x, 240.0);
        assert_eq!(d.chrome.content.x, panel.max_x() + GAP);
        assert_eq!(d.chrome.content.max_x(), 1440.0);
    }

    #[test]
    fn no_panel_leaves_the_page_alone() {
        let d = dock(inset(1200.0), None, PanelSide::Right);
        assert_eq!(d.chrome, inset(1200.0));
        assert!(d.panel.is_none());
    }

    #[test]
    fn a_narrow_page_floats_the_open_panel_then_drops_it() {
        let rail = MIN_PAGE + GAP + RAIL + 1.0;
        // Opened, it still opens: the page keeps the rail's room and the panel
        // floats over its edge.
        let open = dock(inset(rail), Some(Dock::Open), PanelSide::Right);
        let panel = open.panel.unwrap();
        assert_eq!(open.dock, Some(Dock::Open));
        assert_eq!(panel.width, WIDTH);
        assert_eq!(panel.max_x(), 240.0 + rail);
        assert_eq!(open.chrome.content.width, rail - RAIL - GAP);
        assert!(panel.x < open.chrome.content.max_x());
        let left = dock(inset(rail), Some(Dock::Open), PanelSide::Left);
        assert_eq!(left.panel.unwrap().x, 240.0);
        assert_eq!(left.chrome.content.x, 240.0 + RAIL + GAP);
        assert_eq!(
            dock(inset(rail), Some(Dock::Rail), PanelSide::Right).dock,
            Some(Dock::Rail)
        );
        let none = dock(inset(MIN_PAGE), Some(Dock::Open), PanelSide::Right);
        assert!(none.panel.is_none());
        assert_eq!(none.chrome, inset(MIN_PAGE));
    }

    #[test]
    fn a_full_window_page_is_set_on_the_desk_first() {
        let mut full = inset(1440.0);
        full.content = Rect::new(0.0, 0.0, 1440.0, 800.0);
        full.content_inset = false;
        full.content_radius = 0.0;
        let d = dock(full, Some(Dock::Open), PanelSide::Right);
        assert!(d.chrome.content_inset);
        assert_eq!(d.chrome.content.x, CONTENT_INSET);
        assert_eq!(d.panel.unwrap().max_x(), 1440.0 - CONTENT_INSET);
        assert_eq!(d.chrome.content_radius, CONTENT_RADIUS);
    }
}
