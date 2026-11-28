//! The agent tray and the joined tab.
//!
//! The tray is a recessed panel that holds every agent tab, one group per agent
//! under a mono header. The joined tab is the active row drawn in `sheet` and
//! carried to the sidebar's edge by a bridge, so it runs into the page it shows.

use super::*;
use crate::model::Space;
use crate::model::Tone;
use crate::model::agents::{GroupState, runs};
use crate::model::layout::SpaceLayout;

/// Builds the header over one agent's tabs: a status dot, the agent's name in
/// ink and its state beside it, all in mono, the agent's voice.
pub(super) fn build_agent_header(mtm: MainThreadMarker, rect: Rect) -> RowViews {
    let h = rect.height;
    let root = Surface::new(mtm, Fill::Clear, radius::ROW);
    root.setFrame(ns_rect(rect));
    let dot = Surface::new(mtm, Fill::Status(Color::Accent), STATUS_DOT / 2.0);
    dot.setFrame(ns_rect(Rect::new(
        space::S8,
        ((h - STATUS_DOT) / 2.0).round(),
        STATUS_DOT,
        STATUS_DOT,
    )));
    root.addSubview(&dot);
    let name = label(mtm, "", text::CAPTION, Face::Mono, Color::Ink);
    root.addSubview(&name);
    let state = label(mtm, "", text::CAPTION, Face::Mono, Color::Ink2);
    root.addSubview(&state);
    RowViews {
        root,
        badge: None,
        letter: None,
        favicon: None,
        title: Some(name),
        close: None,
        spinner: None,
        emphasis: std::cell::Cell::new(false),
        chevron: None,
        count: None,
        clear: None,
        status: Some(state),
        pulse: Some(dot),
        speaker: None,
        marker: None,
        rule: None,
    }
}

/// X of a header's agent name: after the dot.
const NAME_X: f64 = space::S8 + STATUS_DOT + space::S8;

impl State {
    /// Fills in an agent header: the agent's name and how its tabs are going,
    /// summed over the run of tabs the header leads.
    pub(super) fn update_agent_header(&self, space: &Space, first: TabId, row: &RowViews) {
        let agents = space.section(Section::Agents);
        let agent_of = |t| self.browser.agent_name(t);
        let Some(run) = runs(agents, agent_of)
            .into_iter()
            .find(|r| r.first() == Some(&first))
        else {
            return;
        };
        let controls = run
            .iter()
            .filter_map(|t| self.browser.tab(*t))
            .filter_map(|t| t.agent.as_ref().map(|a| &a.control));
        let state = GroupState::of(controls);
        let (Some(name), Some(status), Some(dot)) = (&row.title, &row.status, &row.pulse) else {
            return;
        };
        set_text(name, self.browser.agent_name(first).unwrap_or("agent"));
        set_text(status, &format!("· {}", state.label()));
        let tone = self.appearance.tone(state);
        let (tint, dot_color) = match tone {
            Tone::Alert => (Color::NeedsYou, Color::NeedsYou),
            Tone::Live => (Color::Ink2, Color::Accent),
            Tone::Quiet => (Color::Ink3, Color::Ink3),
        };
        status.setTextColor(Some(&color(tint)));
        dot.set_fill(Fill::Status(dot_color));
        breathe(dot, tone == Tone::Live);
        let h = row.root.bounds().size.height;
        let w = row.root.bounds().size.width;
        let name_w = text_width(name).min((w - NAME_X) / 2.0);
        place_label(name, NAME_X, name_w, h);
        let state_x = NAME_X + name_w + space::S4;
        place_label(status, state_x, (w - state_x - space::S8).max(0.0), h);
    }

    /// Frames the tray and the joined tab's bridge on one page. The bridge only
    /// shows while the sidebar sits beside the page, not while it floats over it.
    pub(super) fn apply_tray_frames(
        &self,
        page: &PageViews,
        space: &Space,
        layout: &SpaceLayout,
        chrome: &ChromeLayout,
        dragged: Option<SidebarItem>,
    ) {
        match layout.tray {
            Some(rect) => {
                page.tray.setFrame(ns_rect(rect));
                page.tray.setHidden(false);
            }
            None => page.tray.setHidden(true),
        }
        let active = space.active().map(SidebarItem::Tab);
        let row = active
            // In the strip the address bar sits between the tabs and the page,
            // so no row joins it.
            .filter(|item| Some(*item) != dragged && !chrome.sidebar_floats && !layout.is_across())
            .and_then(|item| layout.rect_of(item));
        match row {
            Some(r) => {
                // Starts under the row's rounded end nearest the page and runs to
                // the sidebar's edge, where the page sheet begins.
                let bridge = match self.sidebar.side() {
                    SidebarSide::Left => {
                        let x = r.max_x() - radius::ROW;
                        Rect::new(x, r.y, (chrome.sidebar.width - x).max(0.0), r.height)
                    }
                    SidebarSide::Right => Rect::new(0.0, r.y, r.x + radius::ROW, r.height),
                    SidebarSide::Top => Rect::default(),
                };
                page.bridge.setFrame(ns_rect(bridge));
                page.bridge.setHidden(false);
            }
            None => page.bridge.setHidden(true),
        }
    }
}
