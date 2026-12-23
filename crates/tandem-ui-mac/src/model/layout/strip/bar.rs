//! The strip's fixed parts: the space button at the start of the tab row, and
//! the toolbar row under it.
//!
//! The toolbar row ends in the same tools as the sidebar's shelf. The account
//! sits alone at the outer end, as there. What comes and goes, the update and
//! downloads buttons, sits before what always shows, so settings and agents
//! never move.

use super::super::{
    ADDRESS_HEIGHT, COPY_SIZE, Rect, SIDEBAR_PAD, SidebarChrome, TOOL_GAP, TOOL_SIZE,
    TRAFFIC_LIGHT_ZONE, ToolbarButton,
};
use super::{PART, STRIP_SPACE_MAX, STRIP_TAB_HEIGHT};
use crate::tokens::space;

/// Share of the window the space button may take, so a narrow window keeps
/// room for tabs.
const SPACE_SHARE: f64 = 1.0 / 6.0;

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
    /// Room for the web panel icons, while there are panels.
    pub panels: Option<Rect>,
    /// The restart to update button, while an update waits.
    pub update: Option<Rect>,
    /// The downloads button, while there are downloads to list.
    pub downloads: Option<Rect>,
    /// The agents button.
    pub agents: Rect,
    /// The settings button.
    pub settings: Rect,
    /// The account button, at the row's right end, while the account is on.
    pub account: Option<Rect>,
}

/// What the strip has to make room for.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct StripParts {
    /// The traffic lights' right edge and vertical centre. `None` when they are
    /// hidden for good, as in fullscreen.
    pub lights: Option<(f64, f64)>,
    /// How wide the space button's words are.
    pub space: f64,
    /// How wide the web panel icons are, zero for none.
    pub panels: f64,
    /// An update waits to install.
    pub update: bool,
    /// There are downloads to list.
    pub downloads: bool,
    /// The tandem account is on.
    pub account: bool,
}

/// Lays out the strip's fixed parts for a window `width` wide.
#[must_use]
pub fn strip_bar(width: f64, parts: StripParts) -> StripBar {
    let half = STRIP_TAB_HEIGHT / 2.0;
    let edge = (TRAFFIC_LIGHT_ZONE - STRIP_TAB_HEIGHT) / 4.0;
    let center = parts
        .lights
        .map_or(TRAFFIC_LIGHT_ZONE / 2.0, |(_, cy)| cy)
        .clamp(half + edge, TRAFFIC_LIGHT_ZONE - half - edge);
    let top = (center - half).round();

    // The tab row: the space button, then the space's tabs.
    let lead = parts
        .lights
        .map_or(SIDEBAR_PAD, |(right, _)| right + space::S12);
    let widest = STRIP_SPACE_MAX.min((width * SPACE_SHARE).floor());
    let button_width = (parts.space + 2.0 * space::S12).min(widest);
    let space_button = Rect::new(lead, top, button_width, STRIP_TAB_HEIGHT);
    let tabs_x = space_button.max_x() + PART;
    let tabs = Rect::new(
        tabs_x,
        0.0,
        (width - tabs_x - SIDEBAR_PAD).max(0.0),
        TRAFFIC_LIGHT_ZONE,
    );

    // The toolbar row: buttons and the address bar from the left, tools from
    // the right.
    let mid = TRAFFIC_LIGHT_ZONE + ADDRESS_HEIGHT / 2.0;
    let tool = |x: f64| Rect::new(x, mid - TOOL_SIZE / 2.0, TOOL_SIZE, TOOL_SIZE);
    let mut tools = Vec::with_capacity(ToolbarButton::ALL.len());
    let mut x = SIDEBAR_PAD - 2.0;
    for button in ToolbarButton::ALL {
        tools.push((button, tool(x)));
        x += TOOL_SIZE + TOOL_GAP;
    }
    let mut end = width - SIDEBAR_PAD + 2.0;
    let mut from_right = || {
        let rect = tool(end - TOOL_SIZE);
        end = rect.x - TOOL_GAP;
        rect
    };
    let account = parts.account.then(&mut from_right);
    let settings = from_right();
    let agents = from_right();
    let downloads = parts.downloads.then(&mut from_right);
    let update = parts.update.then(&mut from_right);
    let panels = (parts.panels > 0.0).then(|| {
        let room = Rect::new(
            end - parts.panels,
            TRAFFIC_LIGHT_ZONE,
            parts.panels,
            ADDRESS_HEIGHT,
        );
        end = room.x - TOOL_GAP;
        room
    });
    let address_x = x - TOOL_GAP + space::S8;
    let address_end = end + TOOL_GAP - space::S8;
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
        panels,
        update,
        downloads,
        agents,
        settings,
        account,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::ChromeHit;
    use super::super::STRIP_HEIGHT;
    use super::*;

    fn parts() -> StripParts {
        StripParts {
            lights: Some((78.0, 18.0)),
            space: 60.0,
            ..Default::default()
        }
    }

    #[test]
    fn the_space_button_leads_the_tab_row_after_the_lights() {
        let bar = strip_bar(1200.0, parts());
        assert!(bar.space.x > 78.0);
        assert!(bar.space.max_x() < bar.tabs.x, "the tabs follow it");
        assert!((bar.space.center().1 - 18.0).abs() < 1e-9);
        assert!((bar.tabs.max_x() - (1200.0 - SIDEBAR_PAD)).abs() < 1e-9);
        // A long name stops growing the button, sooner in a narrow window.
        let long = StripParts {
            space: 900.0,
            ..parts()
        };
        assert!((strip_bar(1400.0, long).space.width - STRIP_SPACE_MAX).abs() < 1e-9);
        assert!(strip_bar(640.0, long).space.width < 110.0);
        // Fullscreen: no lights, so the button starts at the edge.
        let full = strip_bar(
            1200.0,
            StripParts {
                lights: None,
                ..parts()
            },
        );
        assert!((full.space.x - SIDEBAR_PAD).abs() < 1e-9);
    }

    #[test]
    fn the_toolbar_row_ends_in_the_shelfs_tools() {
        let bar = strip_bar(1200.0, parts());
        let a = bar.chrome.address;
        assert!(a.y >= bar.tabs.max_y() && a.max_y() < STRIP_HEIGHT);
        let reload = bar.chrome.tool(ToolbarButton::Reload).unwrap();
        assert!(reload.max_x() < a.x);
        assert!(bar.chrome.tool(ToolbarButton::Sidebar).is_some());
        assert_eq!((bar.downloads, bar.update, bar.account), (None, None, None));
        assert!(a.max_x() < bar.agents.x && bar.agents.max_x() < bar.settings.x);
        assert!((bar.settings.center().1 - a.center().1).abs() < 1e-9);
        assert_eq!(
            bar.chrome.hit(a.x + 10.0, a.center().1),
            Some(ChromeHit::Address)
        );
    }

    #[test]
    fn tools_that_come_and_go_move_only_the_address_bar() {
        let rest = strip_bar(1200.0, parts());
        let busy = strip_bar(
            1200.0,
            StripParts {
                downloads: true,
                update: true,
                panels: 90.0,
                ..parts()
            },
        );
        assert_eq!((rest.agents, rest.settings), (busy.agents, busy.settings));
        let order = [
            busy.chrome.address,
            busy.panels.unwrap(),
            busy.update.unwrap(),
            busy.downloads.unwrap(),
            busy.agents,
            busy.settings,
        ];
        assert!(order.windows(2).all(|w| w[0].max_x() < w[1].x), "{order:?}");
        assert_eq!(busy.panels.unwrap().width, 90.0);
    }

    #[test]
    fn the_account_sits_alone_at_the_outer_end() {
        let bar = strip_bar(
            1200.0,
            StripParts {
                account: true,
                ..parts()
            },
        );
        let account = bar.account.unwrap();
        assert!(account.x > bar.settings.max_x());
        assert!(account.max_x() <= 1200.0);
    }
}
